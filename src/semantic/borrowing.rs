use crate::ast::{Expr, Role};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::errors::{SemanticError, SemanticErrorKind};
use super::history::{OwnershipCause, OwnershipEventKind, Transition};
use super::model::BorrowRecord;
use super::state::AccessState;
use crate::semantic::types::canonical_type_name;

impl Analyzer {
    pub(super) fn borrow_case_subject(
        &mut self,
        subject: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some((name, subject_span)) = borrow_base(subject) else {
            return Err(invalid_case_role("abs", "non-binding", span));
        };
        let Some(index) = self.participant(name, *subject_span)? else {
            return Err(invalid_case_role("abs", "non-binding", span));
        };
        self.reject_kept_bits(subject)?;
        self.ensure_place_readable(subject, index, name, *subject_span)?;
        if self.model.bindings[index].role != Role::Abs {
            self.add_borrow(name, borrow_field(subject), index, span);
        }
        Ok(())
    }

    pub(super) fn register_borrow(
        &mut self,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Expr::Borrow { expression, .. } = initializer else { return Ok(()) };
        self.register_borrow_of(expression, span)
    }

    /// Registers the borrow that an `abs` struct field takes on its source
    /// (ADR-0046 2.3). The source is frozen like the owner of an `abs`
    /// binding, until the end of the block that builds the holder. A bare
    /// source is a view like `ref source`; an `abs` binding is already a view,
    /// so it is passed on.
    /// REQ-VIEW-0011, REQ-VIEW-0012: the source of an `abs` field is frozen while the holder lives.
    /// REQ-VIEW-0106: so is a participant that was lent with `ins`.
    /// REQ-VIEW-0094: so is every origin of the views of an `if` or `case` value it holds.
    /// REQ-VIEW-0099: the holder is a temporary until a binding, a field or an element receives
    /// it, so the borrows are recorded as the borrows of a temporary.
    pub(in crate::semantic) fn register_view_borrow(
        &mut self,
        source: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let mark = self.next_borrow_id;
        let result = self.register_held_view_borrow(source, span);
        self.temporary_view_borrows.extend(mark..self.next_borrow_id);
        result?;
        self.reject_kept_bits(source)
    }

    fn register_held_view_borrow(
        &mut self,
        source: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let (explicit, source) = match source {
            Expr::Borrow { expression, .. } => (true, expression.as_ref()),
            other => (false, other),
        };
        // A value that is no place freezes what the views observe that it yields.
        if borrow_base(source).is_none() {
            let depth = self.scopes.len();
            for owner in self.viewed_by(source).bindings() {
                self.freeze_owner(owner, depth, None, span)?;
            }
            return Ok(());
        }
        // A constant, a unit variant, or a fresh value has no binding to freeze.
        let Some(owner_index) = self.root_binding_index(source) else { return Ok(()) };
        if self.model.bindings[owner_index].role == Role::Abs && !explicit {
            return Ok(());
        }
        self.register_borrow_of(source, span)
    }

    /// REQ-VIEW-0002: `ref x` freezes `x`. REQ-OWN-0119: a constant has no owner to freeze. A
    /// value that is no place is observed once the binding that observes it is declared
    /// (`observe_in_binding`).
    fn register_borrow_of(
        &mut self,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some((name, owner_span)) = borrow_base(expression) else { return Ok(()) };
        let Some(owner_index) = self.participant(name, *owner_span)? else { return Ok(()) };
        let arena_reference = self.binding_arena_provenance.contains_key(&owner_index);
        let field = borrow_field(expression);
        self.validate_borrow_target(
            name,
            owner_index,
            expression,
            field.as_deref(),
            arena_reference,
            span,
        )?;
        self.ensure_place_readable(expression, owner_index, name, *owner_span)?;
        self.add_borrow(name, field, owner_index, span);
        Ok(())
    }

    /// Whether the owner `index`, called `name`, still holds what the place `place` in it names:
    /// a field that its owner holds can be observed when another one has left.
    /// REQ-VIEW-0101
    fn ensure_place_readable(
        &self,
        place: &Expr,
        index: usize,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        match field_path(place) {
            Expr::FieldAccess { object, field, .. } => {
                self.ensure_field_access_readable(object, field, span)
            }
            _ => self.ensure_readable(index, name, span),
        }
    }

    fn validate_borrow_target(
        &self,
        name: &str,
        owner_index: usize,
        expression: &Expr,
        field: Option<&str>,
        arena_reference: bool,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.validate_borrow_role(owner_index, field.is_some(), arena_reference, name, span)?;
        if let Some(field_name) = field {
            self.validate_borrow_field(expression, field_name, name, span)?;
        }
        Ok(())
    }

    fn validate_borrow_role(
        &self,
        owner_index: usize,
        reference_field: bool,
        arena_reference: bool,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if !matches!(self.model.bindings[owner_index].role, Role::Erg | Role::Dat | Role::Ins)
            && !(arena_reference && self.model.bindings[owner_index].role == Role::Abs)
            && !(reference_field && self.model.bindings[owner_index].role == Role::Abs)
            && !self.binding_is_generated(owner_index)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidBorrowTarget { name: name.to_owned() },
                span,
            });
        }
        Ok(())
    }

    fn validate_borrow_field(
        &self,
        expression: &Expr,
        field_name: &str,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let owner_expression = match expression {
            Expr::FieldAccess { object, .. } => object.as_ref(),
            _ => expression,
        };
        let Some(owner) = self.place_struct_type(owner_expression) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidBorrowTarget { name: name.to_owned() },
                span,
            });
        };
        if self.struct_field(&owner.name, field_name).is_none() {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownStructField {
                    struct_name: canonical_type_name(&owner),
                    field: field_name.to_owned(),
                },
                span,
            });
        }
        Ok(())
    }

    /// Records what the `abs` binding `index` observes, and freezes it for as long as the binding
    /// lives: the owners that its value, which is no place, is a view of.
    /// REQ-VIEW-0066: the caller records the borrow of a returned view and freezes the source owner.
    /// REQ-OWN-0055: the returned view does not transfer ownership; the source owner stays active.
    /// REQ-VIEW-0092: an `abs` binding of a view made by `raw_slice` freezes its buffer the same way.
    /// REQ-VIEW-0094: so does every origin of the views that an `if` or a `case` yields.
    pub(super) fn observe_in_binding(
        &mut self,
        index: usize,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.reject_kept_bits(initializer)?;
        let origin = self.record_view_origin(index, initializer);
        if borrow_base(super::views::borrowed_value(initializer)).is_some() {
            return Ok(());
        }
        let depth = self.binding_scope_depth[&index];
        for owner in origin.bindings().into_iter().filter(|owner| *owner != index) {
            if self.binding_scope_depth[&owner] > depth {
                return Err(self.escaping_field_view(initializer, Some(owner), span));
            }
            self.freeze_owner(owner, depth, None, span)?;
        }
        Ok(())
    }

    fn add_borrow(
        &mut self,
        owner: &str,
        field: Option<String>,
        owner_index: usize,
        span: SourceSpan,
    ) {
        let depth = self.scopes.len();
        self.add_borrow_at(depth, owner, field, (owner_index, None), span);
    }

    /// Registers a borrow that ends with the scope at `depth` (1 is the
    /// outermost scope of the verb) instead of the current one, so the owner
    /// stays frozen for as long as the binding that holds the view lives.
    /// REQ-VIEW-0002, REQ-VIEW-0004: a temporary read-only view freezes its owner until the end of
    /// the lexical scope.
    pub(super) fn add_borrow_at(
        &mut self,
        depth: usize,
        owner: &str,
        field: Option<String>,
        (owner_index, holder): (usize, Option<usize>),
        span: SourceSpan,
    ) -> usize {
        let borrow_id = self.next_borrow_id;
        self.next_borrow_id += 1;
        self.model.borrows.push(BorrowRecord {
            id: borrow_id,
            owner: owner.to_owned(),
            field,
            scope_depth: depth,
            origin_span: span,
        });
        self.active_borrow_ids.insert(borrow_id);
        self.borrow_owner_indices.insert(borrow_id, owner_index);
        self.scopes[depth - 1].borrow_ids.push(borrow_id);
        let frozen = Transition::new(
            OwnershipEventKind::Frozen,
            OwnershipCause::View { borrow_id, holder },
            span,
        );
        match self.model.bindings[owner_index].access.clone() {
            AccessState::Mutable => self.record_access(
                owner_index,
                AccessState::Frozen { borrow_ids: vec![borrow_id] },
                frozen,
            ),
            AccessState::Frozen { mut borrow_ids } => {
                borrow_ids.push(borrow_id);
                self.record_access(owner_index, AccessState::Frozen { borrow_ids }, frozen);
            }
            AccessState::Suspended { .. } => return borrow_id,
        }
        if !self.model.bindings[owner_index].ownership.is_live() {
            self.record_access(
                owner_index,
                AccessState::Mutable,
                Transition::new(
                    OwnershipEventKind::Released,
                    OwnershipCause::ViewEnded { borrow_id },
                    span,
                ),
            );
        }
        borrow_id
    }
}

fn invalid_case_role(mode: &str, subject: &str, span: SourceSpan) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::InvalidCaseRole {
            mode: mode.to_owned(),
            subject: subject.to_owned(),
        },
        span,
    }
}

fn borrow_base(expression: &Expr) -> Option<(&String, &SourceSpan)> {
    match expression {
        Expr::Identifier { name, span, .. } => Some((name, span)),
        Expr::FieldAccess { object, .. } => borrow_base(object),
        Expr::Index { target, .. } => borrow_base(target),
        _ => None,
    }
}

fn borrow_field(expression: &Expr) -> Option<String> {
    match expression {
        Expr::FieldAccess { field, .. } => Some(field.clone()),
        _ => None,
    }
}

/// The path of fields that the place `place` starts with, up to the first element.
fn field_path(place: &Expr) -> &Expr {
    let mut path = place;
    let mut open = place;
    loop {
        open = match open {
            Expr::Index { target, .. } => {
                path = target;
                target
            }
            Expr::FieldAccess { object, .. } => object,
            _ => return path,
        };
    }
}
