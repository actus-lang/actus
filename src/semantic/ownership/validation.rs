use crate::ast::{Expr, HeldType, Role};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::history::{OwnershipCause, OwnershipEventKind, Transition};
use crate::semantic::state::{AccessState, OwnershipState};

impl Analyzer {
    /// REQ-OWN-0008: `case dat` marks the whole subject `Moved` before the arms are evaluated.
    pub(in crate::semantic) fn consume_case_subject(
        &mut self,
        subject: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let index = self.validate_dat_case_subject(subject, span)?;
        if self.binding_is_scalar(index) {
            return Ok(());
        }
        match self.model.bindings[index].ownership {
            OwnershipState::Active => {
                self.record_ownership(
                    index,
                    OwnershipState::Moved,
                    Transition::moved(OwnershipCause::CaseSubject, span),
                );
                self.ownership_change_spans.insert(index, span);
            }
            OwnershipState::PartiallyMoved { .. }
            | OwnershipState::Moved
            | OwnershipState::Dropped => {
                return Err(SemanticError { kind: self.use_after_move(index), span });
            }
        }
        Ok(())
    }

    /// Hands over the participant that a `?` is written after. Both ways out
    /// of `r?` take the payload of `r`: the `Ok` value goes on, the `Err`
    /// value leaves the verb. `r`, a binding or a field, moves as it does in
    /// `erg x = r;`.
    /// REQ-OWN-0093, BUG-0281
    pub(in crate::semantic) fn consume_try_operand(
        &mut self,
        operand: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        match operand {
            Expr::Grouping { expression, .. } => self.consume_try_operand(expression, span),
            Expr::Identifier { .. } | Expr::FieldAccess { .. } | Expr::Index { .. } => {
                self.consume_owned_source(operand, span, OwnershipCause::Try)
            }
            _ => Ok(()),
        }
    }

    fn validate_dat_case_subject(
        &mut self,
        subject: &Expr,
        span: SourceSpan,
    ) -> Result<usize, SemanticError> {
        let Expr::Identifier { name, span: subject_span, .. } = subject else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidCaseRole {
                    mode: "dat".to_owned(),
                    subject: "non-binding".to_owned(),
                },
                span,
            });
        };
        let participant = self.participant(name, *subject_span)?;
        let owner = participant.filter(|index| self.model.bindings[*index].role != Role::Abs);
        let Some(index) = owner else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidCaseRole {
                    mode: "dat".to_owned(),
                    subject: name.clone(),
                },
                span,
            });
        };
        if self.model.bindings[index].access.is_frozen() {
            return Err(SemanticError {
                kind: SemanticErrorKind::MoveFrozen {
                    name: name.clone(),
                    borrow_ids: self.blocking_borrow_ids(index),
                },
                span,
            });
        }
        self.ensure_arena_references_inactive(index, name, span)?;
        Ok(index)
    }

    pub(in crate::semantic) fn initialize_owner(
        &mut self,
        expression: &Expr,
        span: SourceSpan,
        cause: OwnershipCause,
    ) -> Result<(), SemanticError> {
        let Some(index) = self.validate_owner_source(expression, span)? else { return Ok(()) };
        // A scalar is copied and stays usable (ADR-0126).
        if self.binding_is_scalar(index) {
            return Ok(());
        }
        match self.model.bindings[index].ownership {
            OwnershipState::Active => {
                self.record_ownership(index, OwnershipState::Moved, Transition::moved(cause, span));
                self.ownership_change_spans.insert(index, span);
            }
            OwnershipState::PartiallyMoved { .. }
            | OwnershipState::Moved
            | OwnershipState::Dropped => {
                return Err(SemanticError { kind: self.use_after_move(index), span });
            }
        }
        Ok(())
    }

    /// Moves the source of a value that is stored into an owning slot: an
    /// `erg` or move-only struct field, an enum payload, or an `erg` argument.
    /// A field of an owner moves by its field path (ADR-0046 2.2); any other
    /// source is consumed as for an `erg` binding.
    /// REQ-OWN-0029: the source of a value stored into an owning slot moves, whether the type holds
    /// a resource or only plain data.
    /// REQ-OWN-0083: a plain field of a type parameter's type is moved out like one of an aggregate
    /// type, which is rejected.
    /// REQ-OWN-0135: a part whose slot only observes hands nothing over, whatever takes it.
    pub(in crate::semantic) fn consume_owned_source(
        &mut self,
        expression: &Expr,
        span: SourceSpan,
        cause: OwnershipCause,
    ) -> Result<(), SemanticError> {
        self.reject_move_out_of_view(expression, span)?;
        let moves =
            matches!(expression, Expr::FieldAccess { .. }) && self.moves_as_owned_value(expression);
        if moves || self.is_observed_part(expression) {
            return self.move_dat_argument(expression, span, cause);
        }
        self.initialize_owner(expression, span, cause)
    }

    /// Moves an owner out through the tail value of a block, the value of an
    /// `if` branch or a `case` arm (ADR-0125): the value leaves the block, so
    /// the block's scope must not release it. Only an owner whose type moves
    /// when it is stored is moved; a scalar is copied, and a view or a loan
    /// is not an owner.
    pub(in crate::semantic) fn consume_value_tail(
        &mut self,
        expression: &Expr,
        span: SourceSpan,
        cause: OwnershipCause,
    ) -> Result<(), SemanticError> {
        // The tail is the block's value, even when it is written with `;`,
        // so a call there is received, not discarded (bug #128).
        self.keep_tail_value(expression);
        let index = match expression {
            // A field moves by its path only when its type is move-only.
            Expr::FieldAccess { .. } if self.moves_as_owned_value(expression) => {
                return self.consume_owned_source(expression, span, cause);
            }
            // An element cannot leave its array by value (bug #126). The place that takes the value
            // of the block says whether a part that only observes is one for it.
            Expr::FieldAccess { .. } | Expr::Index { .. } => {
                return self.reject_move_out_of_view(expression, span);
            }
            Expr::Identifier { name, span, .. } => match self.binding(name, *span) {
                Ok(index) => index,
                Err(_) => return Ok(()),
            },
            _ => return Ok(()),
        };
        let binding = &self.model.bindings[index];
        if !matches!(binding.role, Role::Erg | Role::Dat) {
            return Ok(());
        }
        let type_name = self.binding_type_names.get(&index);
        let moves = type_name.is_some_and(|ty| self.type_moves_on_store(ty));
        if !moves {
            return Ok(());
        }
        self.consume_owned_source(expression, span, cause)
    }

    /// Records that the assignment at `span` releases the value the owner
    /// `index` held before it stores the new one (ADR-0125), and makes the
    /// owner live again: it owns the value it was just given. Nothing is
    /// released when the assigned expression itself consumed the old value
    /// (`b = grow(b: dat b)`), and a partially moved owner releases only the
    /// fields it still owned. An owner whose value was moved or dropped holds
    /// nothing: the assignment records no release and only revives it.
    /// REQ-OWN-0049: the assignment makes a moved or dropped binding active again.
    /// REQ-CLEAN-0055: such an assignment releases nothing.
    /// REQ-CLEAN-0085: one to a partly moved owner releases the fields it still owns.
    /// REQ-CLEAN-0068: an arena binding keeps its provenance and the arena it replaces is released.
    /// REQ-CLEAN-0089, BUG-0274: so is the value of a participant lent with `ins`, whose place the
    /// caller owns. A type parameter is judged for the worst case, a resource.
    /// REQ-CG-0024: the assignment to a moved or dropped owner is recorded, so that code
    /// generation builds the new value in storage of its own, unless it `keeps_storage`
    /// (REQ-CLEAN-0068).
    /// REQ-OWN-0116: the owner holds a value again on this path, whatever the paths before it did.
    /// REQ-CLEAN-0107: the value that the assignment ends is whole when it has a drop contract.
    pub(in crate::semantic) fn replace_owned_value(
        &mut self,
        index: usize,
        keeps_storage: bool,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.ensure_binding_ends_whole(index, span)?;
        let binding = &self.model.bindings[index];
        if binding.role == Role::Abs {
            return Ok(());
        }
        let type_name = self.binding_type_names.get(&index);
        let holds_resource = type_name.is_some_and(|ty| self.type_owns_released_resource(ty));
        let moved_fields = match &binding.ownership {
            OwnershipState::Active => Some(Vec::new()),
            OwnershipState::PartiallyMoved { fields } => Some(fields.clone()),
            OwnershipState::Moved | OwnershipState::Dropped => None,
        };
        let released = moved_fields.filter(|_| holds_resource);
        let was_owned = matches!(binding.ownership, OwnershipState::Active);
        self.ended_apart.remove(&index);
        if matches!(binding.ownership, OwnershipState::Moved | OwnershipState::Dropped)
            && !keeps_storage
        {
            self.model.reviving_assignments.push(span);
        }
        if !was_owned {
            self.ownership_change_spans.insert(index, span);
        }
        if let Some(moved_fields) = released {
            self.model.replacement_drops.push(crate::semantic::model::ExplicitDrop {
                binding_index: index,
                span,
                moved_fields,
            });
            self.record_ownership(
                index,
                OwnershipState::Active,
                Transition::new(OwnershipEventKind::Dropped, OwnershipCause::Replacement, span),
            );
        } else if !was_owned {
            self.record_ownership(
                index,
                OwnershipState::Active,
                Transition::new(
                    OwnershipEventKind::Reinitialized,
                    OwnershipCause::Assignment,
                    span,
                ),
            );
        }
        Ok(())
    }

    /// REQ-VIEW-0056: an `ins` loan cannot initialize an owner. REQ-COPY-0031: an `abs` or `ins`
    /// binding of a scalar type is a value and initializes an owner with a copy (BUG-0268).
    /// REQ-VIEW-0091, REQ-VIEW-0059,
    /// REQ-VIEW-0094, REQ-OWN-0005: neither can an `abs` view (a `raw_slice` result, a verb's `abs`
    /// result, an `if` or `case` with a branch that yields a view) or a `ref` borrow.
    fn validate_owner_source(
        &mut self,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<Option<usize>, SemanticError> {
        self.reject_view_as_owner(expression, span)?;
        let Expr::Identifier { name, span: identifier_span, .. } = expression else {
            return Ok(None);
        };
        let Some(index) = self.participant(name, *identifier_span)? else { return Ok(None) };
        if self.model.bindings[index].role == Role::Ins && !self.binding_is_scalar(index) {
            return Err(SemanticError {
                kind: SemanticErrorKind::EscapingLoan { name: name.clone() },
                span,
            });
        }
        if self.model.bindings[index].role == Role::Abs && !self.binding_is_scalar(index) {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidOwnerInitializer { name: name.clone() },
                span,
            });
        }
        if self.model.bindings[index].access.is_frozen() {
            return Err(SemanticError {
                kind: SemanticErrorKind::MoveFrozen {
                    name: name.clone(),
                    borrow_ids: self.blocking_borrow_ids(index),
                },
                span,
            });
        }
        self.ensure_arena_references_inactive(index, name, span)?;
        Ok(Some(index))
    }

    /// `xs[0].x` reads through the element of `xs`, so `xs` and the index must
    /// be readable too: a moved array has no elements (ADR-0126).
    pub(in crate::semantic) fn ensure_indexed_path_readable(
        &mut self,
        object: &Expr,
    ) -> Result<(), SemanticError> {
        let mut path = object;
        while let Expr::FieldAccess { object, .. } = path {
            path = object;
        }
        if matches!(path, Expr::Index { .. }) {
            self.visit_consumed_expression(path)?;
        }
        Ok(())
    }

    pub(in crate::semantic) fn ensure_readable(
        &self,
        index: usize,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        match self.model.bindings[index].ownership {
            OwnershipState::Moved => Err(SemanticError { kind: self.use_after_move(index), span }),
            OwnershipState::Dropped => Err(SemanticError {
                kind: SemanticErrorKind::UseAfterDrop { name: name.to_owned() },
                span,
            }),
            OwnershipState::PartiallyMoved { .. } => {
                Err(SemanticError { kind: self.use_after_move(index), span })
            }
            OwnershipState::Active => self.ensure_arena_alive(index, name, span),
        }
    }

    pub(in crate::semantic) fn ensure_mutable(
        &self,
        index: usize,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.ensure_readable(index, name, span)?;
        self.ensure_writable_role_and_access(index, name, span)
    }

    /// Checks that a whole assignment to the binding `index` is allowed. No
    /// ownership state stands against it, nor does the end of the arena that
    /// the value was placed in, because the assignment reads nothing and gives
    /// the binding a new value; every other check is the one of a live binding:
    /// not `abs`, not frozen. Only `visit_assignment` calls it, so every other
    /// write to a moved binding stays rejected by `ensure_mutable`.
    /// REQ-OWN-0049: a moved, partly moved or dropped binding can be assigned like a live one.
    /// REQ-VIEW-0047: a frozen binding is still rejected.
    pub(in crate::semantic) fn ensure_assignable(
        &self,
        index: usize,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.ensure_writable_role_and_access(index, name, span)
    }

    /// REQ-OWN-0058, REQ-VIEW-0081: an `abs` binding or element place is read-only; only `erg` mutates.
    pub(super) fn ensure_writable_role_and_access(
        &self,
        index: usize,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.model.bindings[index].role == Role::Abs {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidMutation { name: name.to_owned() },
                span,
            });
        }
        if self.model.bindings[index].access.is_frozen() {
            return Err(SemanticError {
                kind: SemanticErrorKind::MutateFrozen {
                    name: name.to_owned(),
                    borrow_ids: self.blocking_borrow_ids(index),
                },
                span,
            });
        }
        Ok(())
    }

    /// REQ-CLEAN-0014: an owner frozen by a live view cannot be dropped. REQ-CLEAN-0011: an `abs`
    /// view or an `ins` loan is never dropped.
    /// REQ-CLEAN-0034: `drop(x)` ends the ownership of `x` and plans its cleanup where it is
    /// written.
    /// REQ-VIEW-0069: a source owner cannot be dropped while a view of it is live.
    /// REQ-OWN-0129: only an owner is dropped.
    /// REQ-CLEAN-0107: an owner with a drop contract is whole when it is dropped.
    pub(in crate::semantic) fn drop_binding(
        &mut self,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let index = self.binding(name, span)?;
        self.reject_write_to_pending_loan(index, "", span)?;
        let binding = &self.model.bindings[index];
        if matches!(binding.role, Role::Abs | Role::Ins) {
            return Err(SemanticError {
                kind: SemanticErrorKind::DropBorrow { name: name.to_owned() },
                span,
            });
        }
        if binding.access.is_frozen() {
            return Err(SemanticError {
                kind: SemanticErrorKind::DropFrozen {
                    name: name.to_owned(),
                    borrow_ids: self.blocking_borrow_ids(index),
                },
                span,
            });
        }
        self.ensure_arena_alive(index, name, span)?;
        self.ensure_arena_references_inactive(index, name, span)?;
        self.ensure_placed_owners_ended(index, span)?;
        self.ensure_binding_ends_whole(index, span)?;
        // Dropping a partially moved owner releases only the paths that are
        // still owned (ADR-0016 invariant 3); the moved paths are recorded so
        // that the backends skip exactly those.
        let moved_fields = match &self.model.bindings[index].ownership {
            OwnershipState::Active => Vec::new(),
            OwnershipState::PartiallyMoved { fields } => fields.clone(),
            // A moved binding is a use of a moved binding; only a second
            // `drop` of a dropped binding is a double drop.
            OwnershipState::Moved => {
                return Err(SemanticError { kind: self.use_after_move(index), span });
            }
            OwnershipState::Dropped => {
                return Err(SemanticError {
                    kind: SemanticErrorKind::DoubleDrop { name: name.to_owned() },
                    span,
                });
            }
        };
        if let Some(held) = self.binding_type_names.get(&index).and_then(|ty| HeldType::of(ty).ok())
        {
            self.record_owned_type(held);
        }
        self.apply_explicit_drop(index, span, moved_fields);
        Ok(())
    }

    /// Marks the owner `index` dropped by the `drop` at `span` and records
    /// the drop, with the field paths that were already moved out.
    fn apply_explicit_drop(&mut self, index: usize, span: SourceSpan, moved_fields: Vec<String>) {
        self.record_ownership(
            index,
            OwnershipState::Dropped,
            Transition::new(OwnershipEventKind::Dropped, OwnershipCause::ExplicitDrop, span),
        );
        self.ownership_change_spans.insert(index, span);
        self.model.explicit_drops.push(crate::semantic::model::ExplicitDrop {
            binding_index: index,
            span,
            moved_fields,
        });
    }
}

impl Analyzer {
    pub(in crate::semantic) fn blocking_borrow_ids(&self, index: usize) -> Vec<usize> {
        match &self.model.bindings[index].access {
            AccessState::Frozen { borrow_ids } => borrow_ids.clone(),
            AccessState::Mutable => Vec::new(),
            AccessState::Suspended { loan_id } => vec![*loan_id],
        }
    }
}
