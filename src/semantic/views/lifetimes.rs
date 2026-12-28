//! A view held by a value belongs to the place that holds the value
//! (ADR-0046 2.3). This module decides how long the source of a view must
//! live when the value is stored in a binding, a field or an element, which
//! views an `if` or `case` value and a `case` pattern variable hold, and
//! which sources a branch join must keep frozen.

use crate::ast::{Expr, Role, TypeName};
use crate::lexer::SourceSpan;

use super::observed::{Origin, OriginRoot};
use crate::semantic::analyzer::{Analyzer, expression_span};
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::history::{OwnershipCause, OwnershipEventKind, Transition, end_of};
use crate::semantic::state::{AccessState, OwnershipState};

impl Analyzer {
    /// Freezes every participant that the views of `value` observe until the end of the scope of
    /// the binding `destination`, which now holds the value (ADR-0046 2.3), with the diagnostics
    /// of a direct construction. A participant that ends before the binding does, one of a deeper
    /// scope or a value that nothing holds, is rejected (`E1018`). Views of `abs` parameters, and
    /// of what the caller handed over, freeze nothing here.
    /// REQ-VIEW-0023: the sources of the views a value holds stay frozen for the scope of its
    /// binding. REQ-VIEW-0024: a source of a deeper scope is rejected. REQ-DIAG-0001: the error
    /// names the field, the origin and the scope that ends it. REQ-VIEW-0105: a source that ends
    /// before a binding whose release acts is rejected.
    pub(in crate::semantic) fn hold_views_in_binding(
        &mut self,
        destination: usize,
        origin: &Origin,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        let span = expression_span(value);
        let depth = self.binding_scope_depth[&destination];
        for root in origin.roots() {
            match root {
                OriginRoot::Temporary(scope) if scope > depth => {
                    return Err(self.escaping_field_view(value, None, span));
                }
                OriginRoot::Binding(owner) if owner != destination => {
                    if self.ends_before(owner, destination) {
                        return Err(self.escaping_field_view(value, Some(owner), span));
                    }
                    self.freeze_owner(owner, depth, Some(destination), span)?;
                }
                // A place of the binding itself (`hold_own_place`), a value that lasts as long
                // as the binding, what the caller keeps, and what is known later.
                OriginRoot::Binding(_)
                | OriginRoot::Temporary(_)
                | OriginRoot::Parameter(_)
                | OriginRoot::Handed(_)
                | OriginRoot::Carried { .. } => {}
            }
        }
        Ok(())
    }

    /// Freezes the binding `index`, a place of which is given a view of another place of it, for
    /// as long as it lives. When its release acts on the views it holds, the place that is viewed
    /// may have ended by then, so it is rejected (`E1018`).
    /// REQ-VIEW-0105, REQ-VIEW-0114
    pub(in crate::semantic) fn hold_own_place(
        &mut self,
        index: usize,
        origin: &Origin,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        if !origin.roots().any(|root| root == OriginRoot::Binding(index)) {
            return Ok(());
        }
        let span = expression_span(value);
        let holder = self.binding_type_names.get(&index);
        if holder.is_none_or(|type_name| self.release_acts(type_name)) {
            return Err(self.escaping_field_view(value, Some(index), span));
        }
        self.freeze_owner(index, self.binding_scope_depth[&index], Some(index), span)
    }

    /// Rejects the assignment of `place`, the binding `index` or a part of it, of the type
    /// `type_name`, with a value that may hold a view of a place that it owns: the assignment ends
    /// the value that the place had. Of what a value views, the binding is known, not the part.
    /// REQ-VIEW-0114
    pub(in crate::semantic) fn reject_view_of_replaced(
        &self,
        index: usize,
        (place, type_name): (&str, Option<&TypeName>),
        origin: &Origin,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let views = origin.roots().any(|root| root == OriginRoot::Binding(index));
        if !views {
            return Ok(());
        }
        let error =
            SemanticError { kind: SemanticErrorKind::ViewOfReplaced(place.to_owned()), span };
        let of_any_place = type_name.is_none_or(|type_name| self.holds_a_place(type_name));
        let of_its_type = type_name.is_none_or(|type_name| self.may_view(type_name, type_name));
        if origin.is_any_place() && of_any_place || !origin.is_any_place() && of_its_type {
            return Err(error);
        }
        if of_any_place {
            self.reject_if_foreign(origin, error);
        }
        Ok(())
    }

    /// Whether the binding `source` ends before `holder` does: its scope is a deeper one, it is a
    /// new value that ends with the statement which declares `holder` (REQ-VIEW-0127), or the
    /// same one and its place is released first, as the later declared one, while a release of
    /// the holder still acts.
    /// REQ-VIEW-0024, REQ-VIEW-0105
    fn ends_before(&self, source: usize, holder: usize) -> bool {
        let depths = (self.binding_scope_depth[&source], self.binding_scope_depth[&holder]);
        depths.0 > depths.1
            || self.ends_with_statement(source, holder)
            || depths.0 == depths.1
                && source > holder
                && self.model.bindings[source].role != Role::Ins
                && self
                    .binding_type_names
                    .get(&holder)
                    .is_none_or(|type_name| self.release_acts(type_name))
    }

    /// Freezes the binding `owner`, which a view observes, for the scope at `depth`. An `abs`
    /// binding that keeps a value that nothing else holds cannot change, so it needs no freeze.
    /// REQ-VIEW-0066: the source of a view is frozen. REQ-VIEW-0101: a field of it may have left.
    /// REQ-VIEW-0106: a participant lent with `ins` is frozen like an owner.
    pub(in crate::semantic) fn freeze_owner(
        &mut self,
        owner: usize,
        depth: usize,
        holder: Option<usize>,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let binding = &self.model.bindings[owner];
        if binding.role == Role::Abs || self.owner_frozen_through(owner, depth, holder.is_some()) {
            return Ok(());
        }
        let name = binding.name.clone();
        if !matches!(binding.ownership, OwnershipState::PartiallyMoved { .. }) {
            self.ensure_readable(owner, &name, span)?;
        }
        let borrow_id = self.add_borrow_at(depth, &name, None, (owner, holder), span);
        if holder.is_some() {
            self.holder_borrow_ids.insert(borrow_id);
        }
        Ok(())
    }

    /// Whether an active borrow of `owner` already lasts to the end of the
    /// scope at `depth`, so the source needs no second borrow.
    fn owner_frozen_through(&self, owner: usize, depth: usize, held: bool) -> bool {
        held && self.model.borrows.iter().any(|record| {
            self.active_borrow_ids.contains(&record.id)
                && record.scope_depth <= depth
                && self.borrow_owner_indices.get(&record.id) == Some(&owner)
        })
    }

    /// What the variable `index` bound by a `case` pattern of `subject` observes and holds
    /// (ADR-0046 2.3). A variable that only observes is a view of the subject; one whose payload
    /// is a view (`views`) observes what the subject's views do. A `dat` variable of any other
    /// payload is an owner. All of them hold the views of the subject.
    /// REQ-VIEW-0026: a pattern variable holds the views of its subject's payload.
    pub(in crate::semantic) fn record_pattern_views(
        &mut self,
        index: usize,
        views: bool,
        subject: &Expr,
    ) {
        self.record_pattern_arena(index, subject);
        let held = self.views_in(subject);
        if self.model.bindings[index].role == Role::Abs {
            let observed = if views { held.clone() } else { self.viewed_by(subject) };
            self.binding_origins.insert(index, observed);
        }
        self.binding_held_views.insert(index, held);
    }

    /// Ends the holder borrows registered since `watermark` (a value of
    /// `next_borrow_id` taken when a branch or arm started) by a branch that
    /// leaves the verb or the loop. The path that continues after the
    /// conditional never stored the view, so its sources are released unless
    /// another active borrow still holds them.
    pub(in crate::semantic) fn end_leaving_holder_borrows(
        &mut self,
        watermark: usize,
        branch_span: SourceSpan,
    ) {
        let ended = self
            .holder_borrow_ids
            .iter()
            .copied()
            .filter(|id| *id >= watermark)
            .collect::<Vec<_>>();
        for borrow_id in ended {
            self.holder_borrow_ids.remove(&borrow_id);
            self.active_borrow_ids.remove(&borrow_id);
            let owner = self.borrow_owner_indices[&borrow_id];
            let still_borrowed = self
                .active_borrow_ids
                .iter()
                .any(|other| self.borrow_owner_indices[other] == owner);
            if !still_borrowed {
                self.record_access(
                    owner,
                    AccessState::Mutable,
                    Transition::new(
                        OwnershipEventKind::Released,
                        OwnershipCause::ViewEnded { borrow_id },
                        end_of(branch_span),
                    ),
                );
            }
        }
    }

    /// Gives back the freezes of the views that were stored in a binding of
    /// an enclosing scope inside a branch. The branch states were restored
    /// before the join, and the freeze belongs to the binding, not to the
    /// branch that stored the view.
    pub(in crate::semantic) fn refreeze_holder_borrows(&mut self, construct_span: SourceSpan) {
        let mut active = self
            .holder_borrow_ids
            .iter()
            .copied()
            .filter(|id| self.active_borrow_ids.contains(id))
            .collect::<Vec<_>>();
        active.sort_unstable();
        for borrow_id in active {
            let owner = self.borrow_owner_indices[&borrow_id];
            let refrozen = Transition::new(
                OwnershipEventKind::Frozen,
                OwnershipCause::ViewRefrozen { borrow_id },
                end_of(construct_span),
            );
            match self.model.bindings[owner].access.clone() {
                AccessState::Mutable => self.record_access(
                    owner,
                    AccessState::Frozen { borrow_ids: vec![borrow_id] },
                    refrozen,
                ),
                AccessState::Frozen { mut borrow_ids } if !borrow_ids.contains(&borrow_id) => {
                    borrow_ids.push(borrow_id);
                    self.record_access(owner, AccessState::Frozen { borrow_ids }, refrozen);
                }
                // The freeze is there, or a loan of the participant ends with its call.
                AccessState::Frozen { .. } | AccessState::Suspended { .. } => {}
            }
        }
    }

    /// Whether two branch states of a binding differ only by the freezes that
    /// views stored in a binding of an enclosing scope put on it
    /// (`holder_borrow_ids`), which belong to the binding, not to a branch, or
    /// by borrows that already ended with the branch's own scope.
    pub(in crate::semantic) fn same_branch_access(
        &self,
        left: &AccessState,
        right: &AccessState,
    ) -> bool {
        self.without_holder_borrows(left) == self.without_holder_borrows(right)
    }

    fn without_holder_borrows(&self, access: &AccessState) -> AccessState {
        let AccessState::Frozen { borrow_ids } = access else { return access.clone() };
        let kept = borrow_ids
            .iter()
            .copied()
            .filter(|id| {
                self.active_borrow_ids.contains(id) && !self.holder_borrow_ids.contains(id)
            })
            .collect::<Vec<_>>();
        if kept.is_empty() {
            AccessState::Mutable
        } else {
            AccessState::Frozen { borrow_ids: kept }
        }
    }
}
