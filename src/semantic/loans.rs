use std::collections::HashMap;

use super::analyzer::Analyzer;
use super::calls::VerbSignature;
use super::calls::shapes::argument_span;
use super::errors::{SemanticError, SemanticErrorKind};
use super::history::{OwnershipCause, OwnershipEventKind, Transition, end_of};
use super::model::ExclusiveLoan;
use super::state::AccessState;
use crate::ast::{Argument, Expr, Role};

type PendingExclusiveLoan = (usize, usize, String, usize, crate::lexer::SourceSpan);

impl Analyzer {
    /// REQ-VIEW-0053: one root resource cannot receive overlapping loans in one call; a loan or a
    /// view of the whole binding overlaps every field of it (BUG-0213).
    fn validate_exclusive_aliases(
        &self,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
    ) -> Result<(), SemanticError> {
        let mut roots: HashMap<usize, (String, String)> = HashMap::new();
        for (argument, parameter_index) in arguments.iter().zip(parameter_indices) {
            let role = &signature.params[*parameter_index].1;
            if !matches!(role, Role::Ins | Role::Abs) {
                continue;
            }
            let Some(root) = self.root_binding_index(&argument.expression) else { continue };
            let path = loan_place_path(&argument.expression);
            if let Some((previous_path, previous_role)) = roots.get(&root)
                && paths_overlap(previous_path, &path)
                && (previous_role == "ins" || *role == Role::Ins)
            {
                return Err(SemanticError {
                    kind: SemanticErrorKind::ExclusiveLoanAlias {
                        name: self.model.bindings[root].name.clone(),
                    },
                    span: argument_span(argument),
                });
            }
            roots.insert(root, (path, role_name(role).to_owned()));
        }
        Ok(())
    }

    /// The participants one call names twice: overlapping loans (REQ-VIEW-0053) and a participant
    /// observed and handed over (REQ-VIEW-0097).
    pub(super) fn validate_argument_aliases(
        &self,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
    ) -> Result<(), SemanticError> {
        self.validate_exclusive_aliases(arguments, parameter_indices, signature)?;
        self.validate_observed_handover_aliases(arguments, parameter_indices, signature)
    }

    /// REQ-VIEW-0097: in one call, a participant that an `abs` argument observes is not also
    /// handed over by an `erg` or `dat` argument, whatever the argument order. A field path
    /// that does not overlap the observed one, and a scalar, which is a value, do not conflict.
    fn validate_observed_handover_aliases(
        &self,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
    ) -> Result<(), SemanticError> {
        let mut seen: Vec<(usize, String, &Role)> = Vec::new();
        for (argument, parameter_index) in arguments.iter().zip(parameter_indices) {
            let role = &signature.params[*parameter_index].1;
            if !matches!(role, Role::Abs | Role::Erg | Role::Dat) {
                continue;
            }
            let Some(root) = self.root_binding_index(&argument.expression) else { continue };
            if self
                .expression_type_name(&argument.expression)
                .is_some_and(|name| super::calls::shapes::is_scalar_name(&name))
            {
                continue;
            }
            let path = field_loan_path(&argument.expression).unwrap_or_default();
            let conflict = seen.iter().find(|(other, other_path, other_role)| {
                *other == root
                    && (**other_role == Role::Abs) != (*role == Role::Abs)
                    && paths_overlap(other_path, &path)
            });
            if let Some((_, _, other_role)) = conflict {
                let handed_over = if *role == Role::Abs { *other_role } else { role };
                return Err(SemanticError {
                    kind: SemanticErrorKind::ObservedAndHandedOver(
                        self.model.bindings[root].name.clone(),
                        if *handed_over == Role::Erg { "erg" } else { "dat" }.to_owned(),
                    ),
                    span: argument_span(argument),
                });
            }
            seen.push((root, path, role));
        }
        Ok(())
    }

    /// REQ-VIEW-0050: each loan has a deterministic id and one record. REQ-VIEW-0055: the loan ends once
    /// and gives the owner back `Mutable` access. REQ-OWN-0054: a loan never changes the ownership.
    pub(super) fn execute_exclusive_loans(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
        call_span: crate::lexer::SourceSpan,
    ) -> Result<(), SemanticError> {
        let mut loans: Vec<PendingExclusiveLoan> = Vec::new();
        for (argument, parameter_index) in arguments.iter().zip(parameter_indices) {
            if let Some(loan) =
                self.prepare_exclusive_loan(callee, argument, *parameter_index, signature)?
            {
                loans.push(loan);
            }
        }
        for (root, loan_id, owner, parameter_index, span) in loans {
            let resumed = self.model.bindings[root].access == AccessState::Suspended { loan_id };
            if resumed {
                self.model.record_access(
                    root,
                    AccessState::Mutable,
                    Transition::new(
                        OwnershipEventKind::Returned,
                        OwnershipCause::LoanEnded { loan_id },
                        end_of(call_span),
                    ),
                );
            }
            self.model.exclusive_loans.push(ExclusiveLoan {
                id: loan_id,
                owner,
                callee: callee.to_owned(),
                parameter: signature.params[parameter_index].0.clone(),
                origin_span: span,
            });
        }
        Ok(())
    }

    /// REQ-VIEW-0054: only an active, mutable owner is lent. REQ-VIEW-0049: it is `Suspended` for the
    /// call. REQ-VIEW-0051, REQ-VIEW-0052: an `ins` binding is forwarded to a helper the same way.
    /// REQ-VIEW-0080: an indexed slot is lent like a binding and ties the array to the call.
    fn prepare_exclusive_loan(
        &mut self,
        callee: &str,
        argument: &Argument,
        parameter_index: usize,
        signature: &VerbSignature,
    ) -> Result<Option<PendingExclusiveLoan>, SemanticError> {
        if signature.params[parameter_index].1 != Role::Ins {
            return Ok(None);
        }
        let Some(root) = self.root_binding_index(&argument.expression) else { return Ok(None) };
        self.reject_loan_through_abs_field(&argument.expression, argument_span(argument))?;
        let field_path = field_loan_path(&argument.expression);
        let field_available = field_path.as_ref().is_some_and(|path| {
            !path.is_empty()
                && self
                    .active_field_loans
                    .iter()
                    .filter(|(owner, _, _)| *owner == root)
                    .all(|(_, active, _)| !paths_overlap(active, path))
        });
        if (!matches!(self.model.bindings[root].access, AccessState::Mutable) && !field_available)
            || !self.model.bindings[root].ownership.is_live()
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidArgumentRole {
                    callee: callee.to_owned(),
                    parameter: signature.params[parameter_index].0.clone(),
                },
                span: argument_span(argument),
            });
        }
        let loan_id = self.next_loan_id;
        self.next_loan_id += 1;
        let owner = self.model.bindings[root].name.clone();
        if matches!(self.model.bindings[root].access, AccessState::Mutable) {
            let cause = OwnershipCause::Loan {
                callee: callee.to_owned(),
                parameter: signature.params[parameter_index].0.clone(),
                loan_id,
            };
            self.model.record_access(
                root,
                AccessState::Suspended { loan_id },
                Transition::new(OwnershipEventKind::Loaned, cause, argument_span(argument)),
            );
        }
        if let Some(field_path) = field_path.filter(|path| !path.is_empty()) {
            self.active_field_loans.push((root, field_path, self.scopes.len()));
        }
        Ok(Some((root, loan_id, owner, parameter_index, argument_span(argument))))
    }
}

impl Analyzer {
    /// REQ-VIEW-0014: an `abs` field only observes its source, so an exclusive loan of a place
    /// whose path goes through an `abs` field would change what the holder may only read. The
    /// loan is rejected with `E1095`, as an assignment through that field is.
    fn reject_loan_through_abs_field(
        &self,
        place: &Expr,
        span: crate::lexer::SourceSpan,
    ) -> Result<(), SemanticError> {
        match place {
            Expr::FieldAccess { object, field, .. } => {
                self.reject_loan_through_abs_field(object, span)?;
                let Some(struct_name) = self.expression_struct_type(object) else { return Ok(()) };
                self.ensure_struct_field_mutable(&struct_name, field, span)
            }
            Expr::Index { target, .. } => self.reject_loan_through_abs_field(target, span),
            _ => Ok(()),
        }
    }
}

pub(super) fn field_loan_path(expression: &crate::ast::Expr) -> Option<String> {
    match expression {
        crate::ast::Expr::Identifier { .. } => Some(String::new()),
        crate::ast::Expr::FieldAccess { object, field, .. } => {
            let prefix = field_loan_path(object)?;
            Some(if prefix.is_empty() { field.clone() } else { format!("{prefix}.{field}") })
        }
        _ => None,
    }
}

/// The path that a loan or a write takes of its root binding: the field path, empty for the whole
/// binding, or [`ELEMENT_PLACE`] for a place reached through an element, which is not split by
/// element and overlaps only the whole binding and other element places.
pub(super) fn loan_place_path(expression: &crate::ast::Expr) -> String {
    field_loan_path(expression).unwrap_or_else(|| ELEMENT_PLACE.to_owned())
}

pub(super) const ELEMENT_PLACE: &str = "[]";

/// REQ-VIEW-0046, REQ-VIEW-0053: an empty path is the whole binding and overlaps every field path
/// of it (BUG-0213); two field paths overlap when one is the other or a field inside it.
pub(super) fn paths_overlap(left: &str, right: &str) -> bool {
    left.is_empty()
        || right.is_empty()
        || left == right
        || left.strip_prefix(right).is_some_and(|suffix| suffix.starts_with('.'))
        || right.strip_prefix(left).is_some_and(|suffix| suffix.starts_with('.'))
}

fn role_name(role: &Role) -> &'static str {
    match role {
        Role::Abs => "abs",
        Role::Ins => "ins",
        _ => "other",
    }
}
