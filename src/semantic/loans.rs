use super::NodeYield;
use super::analyzer::Analyzer;
use super::calls::VerbSignature;
use super::calls::shapes::argument_span;
use super::errors::{SemanticError, SemanticErrorKind};
use super::history::{OwnershipCause, OwnershipEventKind, Transition, end_of};
use super::model::ExclusiveLoan;
use super::state::AccessState;
use super::views::path_prefix;
use crate::ast::{Argument, Expr, Holding, Role};
use crate::semantic::types::canonical_type_name;

type PendingExclusiveLoan = (usize, usize, String, usize, crate::lexer::SourceSpan);

impl Analyzer {
    /// REQ-VIEW-0056, BUG-0287: the name of the `ins` loan that a branch value is: an `ins`
    /// binding of a type that is not a scalar, which is a value (REQ-COPY-0031).
    pub(super) fn branch_loan_name(&self, value: &Expr) -> Option<String> {
        let Expr::Identifier { name, span, .. } = value else { return None };
        let index = self.named_binding(name, *span)?;
        (self.model.bindings[index].role == Role::Ins && !self.binding_is_scalar(index))
            .then(|| name.clone())
    }

    /// REQ-VIEW-0056, BUG-0287: the name of the `ins` loan that an arm of `expression`, an `if` or
    /// a `case`, yields at any depth, or `None`. The value of such a conditional is the loan on
    /// that path, so a place that takes an owner judges it as it judges the loan written alone.
    pub(in crate::semantic) fn loan_of_an_arm(&self, expression: &Expr) -> Option<String> {
        match expression {
            Expr::Grouping { expression, .. } => self.loan_of_an_arm(expression),
            Expr::If { .. } | Expr::Case { .. } => {
                let mut arms = Vec::new();
                super::views::branch_arms(expression, None, &mut arms);
                arms.into_iter().find_map(|(value, _)| self.arm_value(value).loan.clone())
            }
            _ => None,
        }
    }

    /// REQ-VIEW-0056, BUG-0287: an `ins` loan that an arm of a conditional yields does not
    /// become an owner: the place that takes the value of the conditional as an owner rejects
    /// it with the `E1082` of the loan written there alone.
    pub(in crate::semantic) fn reject_loan_of_an_arm(
        &self,
        expression: &Expr,
        span: crate::lexer::SourceSpan,
    ) -> Result<(), SemanticError> {
        match self.loan_of_an_arm(expression) {
            Some(name) => {
                Err(SemanticError { kind: SemanticErrorKind::EscapingLoan { name }, span })
            }
            None => Ok(()),
        }
    }

    /// REQ-VIEW-0053: one root resource cannot receive overlapping loans in one call; a loan or a
    /// view of the whole binding overlaps every field of it (BUG-0213). A scalar that is observed
    /// is read as a value, which no loan overlaps.
    fn validate_exclusive_aliases(
        &self,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
    ) -> Result<(), SemanticError> {
        let mut named: Vec<(usize, String, &Role)> = Vec::new();
        for (argument, parameter_index) in arguments.iter().zip(parameter_indices) {
            let role = &signature.params[*parameter_index].1;
            if !matches!(role, Role::Ins | Role::Abs) {
                continue;
            }
            let Some(root) = self.root_binding_index(&argument.expression) else { continue };
            if *role == Role::Abs && self.has_scalar_type(&argument.expression) {
                continue;
            }
            let path = loan_place_path(&argument.expression);
            let overlaps = named.iter().any(|(other, other_path, other_role)| {
                *other == root
                    && paths_overlap(other_path, &path)
                    && (**other_role == Role::Ins || *role == Role::Ins)
            });
            if overlaps {
                return Err(SemanticError {
                    kind: SemanticErrorKind::ExclusiveLoanAlias {
                        name: self.model.bindings[root].name.clone(),
                    },
                    span: argument_span(argument),
                });
            }
            named.push((root, path, role));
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
            if self.is_scalar_value(&argument.expression) {
                continue;
            }
            let path = loan_place_path(&argument.expression);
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
                self.record_access(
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
        self.reject_change_through_view(&argument.expression, argument_span(argument))?;
        // Another field of the binding may be lent by the same call; the fields are disjoint
        // (`validate_exclusive_aliases`).
        if !self.can_be_lent(&argument.expression, root) {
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
            self.record_access(
                root,
                AccessState::Suspended { loan_id },
                Transition::new(OwnershipEventKind::Loaned, cause, argument_span(argument)),
            );
        }
        Ok(Some((root, loan_id, owner, parameter_index, argument_span(argument))))
    }
}

impl Analyzer {
    /// Rejects a change of `place`: an assignment to a part of it, an exclusive loan of it, or an
    /// action of the language that takes it with `ins`. A field or an element on the way that only
    /// observes leads to a participant that another owner keeps, and the holder may only read it.
    /// REQ-VIEW-0014, REQ-VIEW-0122
    pub(in crate::semantic) fn reject_change_through_view(
        &self,
        place: &Expr,
        span: crate::lexer::SourceSpan,
    ) -> Result<(), SemanticError> {
        if let Expr::FieldAccess { object: from, .. } | Expr::Index { target: from, .. } = place {
            self.reject_change_through_view(from, span)?;
        }
        self.reject_change_of_observed_part(place, span)
    }

    /// Rejects a change of `part` when it is a field or an element that only observes: the field
    /// is declared `abs`, or the slot of the type is, as in `Hold[abs Page]` and in
    /// `Array[abs Page, 2]`. The parts of the place are not judged yet.
    /// REQ-VIEW-0014, REQ-VIEW-0122, REQ-TYPE-0084
    pub(in crate::semantic) fn reject_change_of_observed_part(
        &self,
        part: &Expr,
        span: crate::lexer::SourceSpan,
    ) -> Result<(), SemanticError> {
        let kind = match part {
            Expr::FieldAccess { object, field, .. } => {
                let Some(holder) = self.place_struct_type(object) else { return Ok(()) };
                self.ensure_struct_field_mutable(&holder, field, span)?;
                let struct_name = canonical_type_name(&holder);
                SemanticErrorKind::FrozenStructField { struct_name, field: field.clone() }
            }
            Expr::Index { target, .. } => SemanticErrorKind::ObservedElement(path_prefix(target)),
            _ => return Ok(()),
        };
        // A part that left its holder is not read again, so the declarations answer for it.
        let held = self.offered(part).and_then(NodeYield::named_type);
        match held.is_some_and(|held| held.holding != Holding::Owned) {
            true => Err(SemanticError { kind, span }),
            false => Ok(()),
        }
    }
}

/// The path that a loan, a view or a write takes of its root binding: the fields up to the first
/// element, empty for the whole binding. An element is not told from the other elements of its
/// array.
/// REQ-VIEW-0053
pub(super) fn loan_place_path(place: &Expr) -> String {
    match place {
        Expr::FieldAccess { object, field, .. } if !object.is_element_place() => {
            field_path(&loan_place_path(object), field)
        }
        Expr::FieldAccess { object: place, .. }
        | Expr::Index { target: place, .. }
        | Expr::Grouping { expression: place, .. } => loan_place_path(place),
        _ => String::new(),
    }
}

/// The path of the field `field` of the place at `path`.
pub(super) fn field_path(path: &str, field: &str) -> String {
    match path.is_empty() {
        true => field.to_owned(),
        false => format!("{path}.{field}"),
    }
}

/// REQ-VIEW-0046, REQ-VIEW-0053: an empty path is the whole binding and overlaps every field path
/// of it (BUG-0213); two field paths overlap when one is the other or a field inside it.
pub(super) fn paths_overlap(left: &str, right: &str) -> bool {
    left.is_empty()
        || right.is_empty()
        || left == right
        || left.strip_prefix(right).is_some_and(|suffix| suffix.starts_with('.'))
        || right.strip_prefix(left).is_some_and(|suffix| suffix.starts_with('.'))
}
