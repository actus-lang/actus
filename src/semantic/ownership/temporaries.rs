//! Values that an expression produces and no binding receives (ADR-0125, bug
//! #128). A call result that a statement discards (`make();`), the `Ok`
//! payload of a `?` that a statement discards (`load()?;`, bug #221) and a
//! call or a literal that a field or an element is read from
//! (`pair().a.id`, `make()[0u32]`, `W { b: buf, n: 3, }.n`, `Buffer[3][0u32]`)
//! are temporaries: nothing owns them, so the analyzer records their release
//! right after the expression that last reads them, and code generation runs
//! it.

use crate::ast::{Expr, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::shapes::expression_span;
use crate::semantic::cleanup::TemporaryRelease;
use crate::semantic::errors::SemanticError;
use crate::semantic::history::{OwnershipCause, OwnershipEventKind, Transition, end_of};
use crate::semantic::state::{AccessState, OwnershipState};
use crate::semantic::views::borrowed_value;

impl Analyzer {
    /// Records the release of the value of the expression statement
    /// `expression` at `statement_span` when the statement discards it: a
    /// call, a literal, a constructor, or the `Ok` payload of a `?`, written with its `;`. The tail of a
    /// block without `;` is the block's value, which its receiver owns.
    /// REQ-CLEAN-0040, REQ-CLEAN-0041: a discarded call result is a temporary released at the end
    /// of its statement.
    /// REQ-CLEAN-0083: so is the `Ok` payload of a `?` statement (`load()?;`).
    pub(in crate::semantic) fn release_discarded_value(
        &mut self,
        expression: &Expr,
        statement_span: SourceSpan,
    ) {
        if statement_span.end == expression_span(expression).end {
            return;
        }
        self.record_discarded_value(expression);
    }

    /// [`Analyzer::release_discarded_value`] for a value that nothing receives: a statement that
    /// discards it, or an arm of a `case` that is a statement.
    pub(in crate::semantic) fn record_discarded_value(&mut self, expression: &Expr) {
        if let Some(span) = made_value_span(expression) {
            self.record_temporary(expression, (span, span), None);
        } else if let Some(read) = TemporaryRead::of(expression) {
            // The field that the statement reads is discarded with the rest.
            self.record_temporary(read.value, read.spans(expression), None);
        }
    }

    /// Whether `tail` ends an arm of a conditional whose value nothing receives (REQ-CLEAN-0098).
    pub(in crate::semantic) fn is_unreceived(&self, tail: &Expr) -> bool {
        self.nodes.unreceived_values.contains(&tail.id())
    }

    /// REQ-CLEAN-0098: records the release of `tail`, the value that an arm of a conditional has
    /// handed over, when nothing receives the value of the conditional: the value it makes, or
    /// the owner that it names and that has left its binding for it.
    pub(in crate::semantic) fn release_unreceived(&mut self, tail: &Expr) {
        if !self.is_unreceived(tail) {
            return;
        }
        let span = expression_span(tail);
        let handed_over = match tail {
            Expr::Identifier { name, .. } => self
                .binding(name, span)
                .is_ok_and(|index| self.model.bindings[index].ownership == OwnershipState::Moved),
            Expr::FieldAccess { .. } if !Self::reads_temporary(tail) => {
                self.moves_as_owned_value(tail) && !self.reads_view_field(tail)
            }
            _ => return self.record_discarded_value(tail),
        };
        if handed_over {
            self.release_after(tail, span);
        }
    }

    /// REQ-TYPE-0020: records the release of the value of the operand of `drop(operand);`, a
    /// temporary like the one of a call that is a statement of its own.
    pub(in crate::semantic) fn release_dropped_value(&mut self, operand: &Expr) {
        let span = expression_span(operand);
        self.record_temporary(operand, (span, span), None);
    }

    /// Records the release of `value`, which nothing holds, after the expression at `span`.
    /// REQ-CLEAN-0040
    pub(in crate::semantic) fn release_after(&mut self, value: &Expr, span: SourceSpan) {
        self.record_temporary(value, (expression_span(value), span), None);
    }

    /// Records that the value which `written` makes, and which the action at `span` only reads,
    /// ends after the action, because nothing holds it: the result of a call, a constructor, the
    /// value of a conditional, or the value that `written` reads a part of. A conditional after
    /// `ref` observes what its arms name, so it has no value of its own.
    /// REQ-CLEAN-0101
    pub(in crate::semantic) fn release_read_operand(&mut self, written: &Expr, span: SourceSpan) {
        let written = written.ungrouped();
        let operand = borrowed_value(written);
        if self.is_scalar_value(operand) || self.is_observed(operand) {
            return;
        }
        if TemporaryRead::of(operand).is_some()
            || made_value_span(operand).is_some()
            || matches!(written, Expr::If { .. } | Expr::Case { .. })
        {
            self.release_observed(operand, span);
        }
    }

    /// Records that `operand`, which the action at `span` only observes and which nothing holds,
    /// ends after the action. An action that observes a part takes nothing out of the value that
    /// the part is in, so the whole value ends then, also when the action names the part with `ref`.
    /// REQ-OWN-0105, REQ-CLEAN-0101
    pub(in crate::semantic) fn release_observed(&mut self, operand: &Expr, span: SourceSpan) {
        let value = TemporaryRead::of(operand).map_or(operand, |read| read.value);
        self.release_after(value, span);
    }

    /// Takes back the release that `release_discarded_value` recorded for
    /// `expression` when it turns out to be the value of its block: the tail
    /// of an `if` branch or a `case` arm, which its receiver owns.
    pub(in crate::semantic) fn keep_tail_value(&mut self, expression: &Expr) {
        let Some(span) = made_value_span(expression) else {
            return self.release_read_temporary(expression);
        };
        self.model
            .temporary_releases
            .retain(|temporary| temporary.span != span || temporary.release_after != span);
    }

    /// Analyses the value a field path starts from when no binding holds it:
    /// a call result, a struct literal or any other expression (bug #252). It
    /// takes part in the action like any value, so a call or a literal moves
    /// what it receives, and its names and roles are checked. A path that
    /// starts at a binding is checked by its field path instead, and one that
    /// starts at an element by `ensure_indexed_path_readable`.
    /// REQ-OWN-0006, REQ-COPY-0002, REQ-OWN-0039: the object of a field read moves its sources.
    pub(in crate::semantic) fn visit_field_read_object(
        &mut self,
        object: &Expr,
    ) -> Result<(), SemanticError> {
        let mut base = object;
        while let Expr::FieldAccess { object, .. } = base {
            base = object;
        }
        if matches!(base, Expr::Identifier { .. } | Expr::Index { .. }) {
            return Ok(());
        }
        self.visit_consumed_expression(base)
    }

    /// Records the release of the value that the field or element read
    /// `expression` starts from, once the read is evaluated. Only the
    /// outermost read of a path releases it: the read of a longer path takes
    /// the place of the one recorded for a part of it. A read that yields a
    /// scalar, or a view the value holds, ends the whole value; one that
    /// yields an owner takes it out of the value, which ends without it.
    /// REQ-CLEAN-0040, REQ-CLEAN-0041: a call read through a field or an element is released after
    /// the outermost read.
    /// REQ-CLEAN-0090: an owner that is read is taken out of the value.
    pub(in crate::semantic) fn release_read_temporary(&mut self, expression: &Expr) {
        let Some(read) = TemporaryRead::of(expression) else { return };
        let taken = self.field_taken_by(&read, expression);
        self.record_temporary(read.value, read.spans(expression), taken);
    }

    /// The path of the owner that `expression`, the read `read`, takes out of the value it
    /// starts from; `None` for a scalar and for a view, which have no owner to take.
    fn field_taken_by(&self, read: &TemporaryRead<'_>, expression: &Expr) -> Option<String> {
        let path = read.path.as_ref()?;
        if !self.moves_as_owned_value(expression) || self.reads_view_field(expression) {
            return None;
        }
        Some(path.clone())
    }

    /// Whether the field path `expression` passes through a view that a struct holds.
    pub(in crate::semantic) fn reads_view_field(&self, expression: &Expr) -> bool {
        let Expr::FieldAccess { object, field, .. } = expression.ungrouped() else { return false };
        self.view_field_role(object, field).is_some() || self.reads_view_field(object)
    }

    /// Whether `expression` reads a field or an element of a value that nothing holds.
    /// REQ-CLEAN-0090
    pub(in crate::semantic) fn reads_temporary(expression: &Expr) -> bool {
        TemporaryRead::of(expression).is_some()
    }

    /// Whether `expression` reads an owner, or a value that is no scalar, out of a value that
    /// nothing holds: what it yields belongs to nobody else, like the result of a call.
    /// REQ-CLEAN-0090
    pub(in crate::semantic) fn reads_fresh_value(&self, expression: &Expr) -> bool {
        TemporaryRead::of(expression).is_some_and(|read| {
            self.abs_view_result(read.value).is_none()
                && self.moves_as_owned_value(expression)
                && !self.reads_view_field(expression)
        })
    }

    /// The type of the value that nobody holds and that the place `part` is a part of: a value that
    /// the statement makes, whether a step keeps it because an index behind it can leave or not.
    /// REQ-VIEW-0127, REQ-OWN-0138
    pub(in crate::semantic) fn unheld_whole(&self, part: &Expr) -> Option<TypeName> {
        if let Some(read) = TemporaryRead::of(part) {
            let lent = self.abs_view_result(read.value).is_some();
            return self.spelled_type(read.value).filter(|_| !lent);
        }
        let is_part = matches!(part, Expr::FieldAccess { .. } | Expr::Index { .. });
        let root = self.root_binding_index(part).filter(|_| is_part)?;
        let step = self.steps_of_fresh_values.contains(&root);
        self.binding_type_names.get(&root).filter(|_| step).cloned()
    }

    /// Whether `expression` reads an owner out of a value that nothing holds and that a step of
    /// the statement keeps, because an index behind it can leave.
    /// REQ-CLEAN-0090, REQ-OWN-0138
    fn reads_part_of_step(&self, expression: &Expr) -> bool {
        !matches!(expression, Expr::Identifier { .. })
            && self.is_in_step_of_fresh_value(expression)
            && self.moves_as_owned_value(expression)
            && !self.reads_view_field(expression)
    }

    /// Rejects an `abs` binding of a part that cannot leave the value that nothing holds: the
    /// binding is the only participant that reaches what it holds, so it can hold a field that
    /// leaves, as an owner does, and no value field and no element.
    /// REQ-CLEAN-0090, REQ-CLEAN-0082
    pub(in crate::semantic) fn reject_held_part(
        &mut self,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        let owner = self.reads_part_of_step(value)
            && self.spelled_type(value).is_some_and(|held| self.type_holds_resource(&held));
        if !owner && !self.reads_fresh_value(value) {
            return Ok(());
        }
        let span = expression_span(value);
        self.consume_owned_source(value, span, OwnershipCause::Binding)
    }

    /// Records that the temporary `value` is
    /// released after the second of the `spans`, without the field `taken`;
    /// the first is its own. An expression the analyzer visits twice is
    /// recorded once in a verb, as its last visit tells.
    /// REQ-VIEW-0091, REQ-VIEW-0059, REQ-CLEAN-0063: an `abs` view (a `raw_slice` result, a verb's
    /// `abs` result) owns nothing and is never released.
    fn record_temporary(
        &mut self,
        value: &Expr,
        (span, release_after): (SourceSpan, SourceSpan),
        taken: Option<String>,
    ) {
        let Some(type_name) = self.spelled_type(value).filter(|_| !value.always_leaves()) else {
            return;
        };
        if self.is_value_type(&type_name) || self.abs_view_result(value).is_some() {
            return;
        }
        let start = self.model.verb_cleanups.last().map_or(0, |record| record.temporaries.start);
        let release = TemporaryRelease { span, release_after, type_name, taken };
        // The last recording also tells when it ends among those that end after one expression.
        let releases = &mut self.model.temporary_releases;
        if let Some(at) = releases[start..].iter().position(|temporary| temporary.span == span) {
            releases.remove(start + at);
        }
        releases.push(release);
    }
}

/// The span of `expression` when it makes a value.
fn made_value_span(expression: &Expr) -> Option<SourceSpan> {
    match expression {
        Expr::Call { span, .. }
        | Expr::Try { span, .. }
        | Expr::StructLit { span, .. }
        | Expr::Constructor { span, .. }
        | Expr::BufferLiteral { span, .. } => Some(*span),
        _ => None,
    }
}

/// The read of a field or an element of a value that no binding holds. `ref` names the part and
/// takes nothing out of the value, so it is seen through like parentheses.
/// REQ-OWN-0105
struct TemporaryRead<'a> {
    /// The value that the path starts from: `pair()` in `pair().a.id`.
    value: &'a Expr,
    /// The path of fields, `a.id`; `None` when it passes through an element.
    path: Option<String>,
}

impl<'a> TemporaryRead<'a> {
    /// `None` when the path starts at a binding or anything else.
    fn of(expression: &'a Expr) -> Option<Self> {
        let (base, field) = match borrowed_value(expression) {
            Expr::FieldAccess { object, field, .. } => (object, Some(field)),
            Expr::Index { target, .. } => (target, None),
            _ => return None,
        };
        match borrowed_value(base) {
            Expr::FieldAccess { .. } | Expr::Index { .. } => {
                let Self { value, path } = Self::of(base)?;
                let path = path.zip(field).map(|(path, field)| format!("{path}.{field}"));
                Some(Self { value, path })
            }
            value @ (Expr::Call { .. } | Expr::StructLit { .. } | Expr::BufferLiteral { .. }) => {
                Some(Self { value, path: field.cloned() })
            }
            _ => None,
        }
    }

    /// The span of the value and of the read `expression` of it.
    fn spans(&self, expression: &Expr) -> (SourceSpan, SourceSpan) {
        (expression_span(self.value), expression_span(expression.ungrouped()))
    }
}

impl Analyzer {
    /// Ends the views of the temporaries that the call `call` took, when the
    /// call's result cannot hold a view: the callee received them with `dat`
    /// or `erg` and released them at its exits, so no participant observes
    /// their sources after the call. `mark` is `next_borrow_id` before the
    /// call was analysed.
    /// REQ-VIEW-0099: a view held by a temporary ends after the call it is handed to.
    pub(in crate::semantic) fn end_views_of_consumed_temporaries(
        &mut self,
        call: &Expr,
        mark: usize,
    ) {
        let keeps_views = self.type_of(call).is_none()
            || self.holds_view(call)
            || self.abs_view_result(call).is_some();
        if !keeps_views {
            self.end_temporary_view_borrows(mark, expression_span(call));
        }
    }

    /// Ends every borrow that a temporary took since `mark` and that no
    /// receiver kept, at the end of `span`: the end of a call that consumed
    /// the temporary, or of the statement that discarded it. The source is
    /// mutable again unless another active borrow still holds it.
    /// REQ-VIEW-0099: a view held by a temporary ends when the temporary ends.
    pub(in crate::semantic) fn end_temporary_view_borrows(
        &mut self,
        mark: usize,
        span: SourceSpan,
    ) {
        let mut ended = self
            .temporary_view_borrows
            .iter()
            .copied()
            .filter(|id| *id >= mark)
            .collect::<Vec<_>>();
        ended.sort_unstable();
        for borrow_id in ended {
            self.temporary_view_borrows.remove(&borrow_id);
            self.release_temporary_borrow(borrow_id, span);
        }
    }

    /// Ends the views of the binding `index` that the value which an assignment gives it took since
    /// `mark`: no part of the value that it replaces has the type of a view in the new one
    /// (REQ-VIEW-0114), so they observe nothing that is left.
    /// REQ-VIEW-0114
    pub(in crate::semantic) fn end_views_of_replaced(
        &mut self,
        index: usize,
        mark: usize,
        span: SourceSpan,
    ) {
        let owners = &self.borrow_owner_indices;
        let of_index = |id: &usize| *id >= mark && owners.get(id) == Some(&index);
        let ended = self.temporary_view_borrows.iter().copied().filter(of_index);
        for borrow_id in ended.collect::<Vec<_>>() {
            self.temporary_view_borrows.remove(&borrow_id);
            self.release_temporary_borrow(borrow_id, span);
        }
    }

    /// Ends the views that `part`, the read of an owner in a value that nothing holds, leaves behind
    /// when the owner is taken out: the rest of the value is released with them after the read, and
    /// the owner holds the views that its own type can hold. An owner of a type parameter may hold
    /// each view of the value that it was a part of.
    /// REQ-VIEW-0123
    pub(in crate::semantic) fn end_views_left_behind(&mut self, part: &Expr) {
        let Some(taken) = self.nodes.read_borrows.get(&part.id()).cloned() else { return };
        let may_hold_any =
            self.spelled_type(part).is_some_and(|part| self.owns_type_parameter(&part));
        let whole = TemporaryRead::of(part).filter(|_| may_hold_any).map(|read| read.value);
        let held = self.views_in(whole.unwrap_or(part)).bindings();
        let owners = &self.borrow_owner_indices;
        let left = |id: &usize| !owners.get(id).is_some_and(|owner| held.contains(owner));
        let ended = self.temporary_view_borrows.range(taken).copied().filter(left);
        for borrow_id in ended.collect::<Vec<_>>() {
            self.temporary_view_borrows.remove(&borrow_id);
            self.release_temporary_borrow(borrow_id, expression_span(part));
        }
    }

    /// The views that the temporaries of `value` hold are received, so they do not end with them.
    /// REQ-VIEW-0099, REQ-VIEW-0115
    pub(in crate::semantic) fn keep_temporary_views(&mut self, value: &Expr) {
        let sources = self.views_in(value).bindings();
        let owners = &self.borrow_owner_indices;
        self.temporary_view_borrows
            .retain(|id| !owners.get(id).is_some_and(|owner| sources.contains(owner)));
    }

    fn release_temporary_borrow(&mut self, borrow_id: usize, span: SourceSpan) {
        if !self.active_borrow_ids.remove(&borrow_id) {
            return;
        }
        for frame in &mut self.scopes {
            frame.borrow_ids.retain(|id| *id != borrow_id);
        }
        let Some(owner) = self.borrow_owner_indices.get(&borrow_id).copied() else { return };
        let still_borrowed = self
            .active_borrow_ids
            .iter()
            .any(|other| self.borrow_owner_indices.get(other) == Some(&owner));
        if !still_borrowed {
            self.record_access(
                owner,
                AccessState::Mutable,
                Transition::new(
                    OwnershipEventKind::Released,
                    OwnershipCause::ViewEnded { borrow_id },
                    end_of(span),
                ),
            );
        }
    }
}
