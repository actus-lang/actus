//! The roles of the arguments of a call that writes none (ADR-0060).
//!
//! REQ-OWN-0133: the role that the analysis finds is written into the program that it judged, so a
//! later phase reads one role of an argument, whether the program wrote it or not.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    Argument, ArgumentRoleResolution, DispatchMode, Expr, NodeId, NodeIds, OwnerId, Program,
    Rewriting, Role,
};
use crate::lexer::SourceSpan;

use super::VerbSignature;
use super::analyzer::Analyzer;
use super::model::{ArgumentRoleFact, ArgumentRoleSource};
use super::shapes::argument_span;

impl Analyzer {
    /// REQ-OWN-0062: an explicit role is kept as written. REQ-OWN-0063: a role that cannot be proven is
    /// left omitted, so the role validation rejects the call.
    /// REQ-OWN-0133: an `ins` that is inferred is kept for the program that was judged
    /// ([`write_inferred_loans`]). An omitted `abs` of a scalar stays omitted there: a scalar is a
    /// value.
    pub(super) fn resolve_argument_roles(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        parameter_indices: &[usize],
        (signature, is_role_method): (&VerbSignature, bool),
        call_span: SourceSpan,
    ) -> Vec<Argument> {
        arguments
            .iter()
            .zip(parameter_indices)
            .map(|(argument, parameter_index)| {
                let expected_role = &signature.params[*parameter_index].1;
                if let Some(role) = &argument.role {
                    let source = match argument.role_resolution {
                        ArgumentRoleResolution::Inferred => ArgumentRoleSource::Inferred,
                        _ => ArgumentRoleSource::Explicit,
                    };
                    self.record_argument_role(
                        callee,
                        &signature.params[*parameter_index].0,
                        role.clone(),
                        source,
                        call_span,
                        argument,
                    );
                    return argument.clone();
                }
                let inferred = self
                    .infer_argument_role(
                        callee,
                        argument,
                        *parameter_index,
                        expected_role,
                        signature,
                    )
                    .filter(|_| !is_role_method);
                let Some(role) = inferred else { return argument.clone() };
                if role == Role::Ins {
                    self.nodes.inferred_loans.insert(argument.expression.id());
                }
                let mut resolved = argument.clone();
                resolved.role = Some(role.clone());
                resolved.role_resolution = ArgumentRoleResolution::Inferred;
                self.record_argument_role(
                    callee,
                    &signature.params[*parameter_index].0,
                    role,
                    ArgumentRoleSource::Inferred,
                    call_span,
                    &resolved,
                );
                resolved
            })
            .collect()
    }

    /// REQ-OWN-0059: only a static call of a local verb with an `abs` or `ins` parameter is inferred.
    /// REQ-OWN-0060: `erg` and `dat` are never inferred. REQ-OWN-0061: nor through dynamic dispatch or an
    /// external call. The caller leaves out a role method, which no verb of the unit is.
    fn infer_argument_role(
        &self,
        callee: &str,
        argument: &Argument,
        parameter_index: usize,
        expected_role: &Role,
        signature: &VerbSignature,
    ) -> Option<Role> {
        if !self.local_signatures.contains(callee)
            || signature.external
            || signature
                .dynamic_params
                .get(parameter_index)
                .is_some_and(|mode| *mode != DispatchMode::Static)
        {
            return None;
        }
        match expected_role {
            Role::Abs if self.infer_abs_argument(argument) => Some(Role::Abs),
            Role::Ins if self.infer_ins_argument(argument) => Some(Role::Ins),
            _ => None,
        }
    }

    /// REQ-VIEW-0083: an omitted `abs` role is inferred for a readable `abs` binding of a scalar
    /// type only. REQ-OWN-0061, REQ-OWN-0089: a view of a participant is never inferred; it
    /// writes its role (ADR-0151).
    fn infer_abs_argument(&self, argument: &Argument) -> bool {
        matches!(argument.expression, Expr::Identifier { .. })
            && self.is_borrow_argument(&argument.expression)
            && self
                .root_binding_index(&argument.expression)
                .is_some_and(|index| self.binding_is_scalar(index))
    }

    /// REQ-VIEW-0084: an omitted `ins` role is inferred for an active, mutable `ins` binding only.
    /// REQ-OWN-0061: never for an aggregate or a buffer.
    fn infer_ins_argument(&self, argument: &Argument) -> bool {
        let Some(root) = self.root_binding_index(&argument.expression) else { return false };
        self.model.bindings[root].role == Role::Ins
            && matches!(argument.expression, Expr::Identifier { .. })
            && (self.binding_is_scalar(root)
                || self
                    .binding_type_names
                    .get(&root)
                    .is_some_and(|ty| ty.is_language_type("String")))
            && self.is_exclusive_owner(&argument.expression)
    }

    fn record_argument_role(
        &mut self,
        callee: &str,
        parameter: &str,
        role: Role,
        source: ArgumentRoleSource,
        call_span: SourceSpan,
        argument: &Argument,
    ) {
        self.model.argument_roles.push(ArgumentRoleFact {
            callee: callee.to_owned(),
            parameter: parameter.to_owned(),
            role,
            source,
            call_span,
            argument_span: argument_span(argument),
        });
    }
}

/// The arguments of the calls of each owner that takes part as `ins` without the word, by the node
/// of the argument.
/// REQ-OWN-0133
pub(in crate::semantic) type InferredLoans = BTreeMap<OwnerId, BTreeSet<NodeId>>;

/// Writes `ins` at every argument of `program` that `loans` names, marked as inferred.
/// REQ-OWN-0133
pub(in crate::semantic) fn write_inferred_loans(program: &mut Program, loans: &InferredLoans) {
    program.for_each_verb_mut(|owner, verb| {
        if let Some(lent) = loans.get(&owner) {
            verb.rewrite_body(&mut LoanWords { lent });
        }
    });
}

/// The arguments of the owner whose omitted `ins` is written.
struct LoanWords<'a> {
    lent: &'a BTreeSet<NodeId>,
}

impl Rewriting for LoanWords<'_> {
    fn expression(&mut self, expression: &mut Expr, _ids: &mut NodeIds) {
        let Expr::Call { arguments, .. } = expression else { return };
        for argument in arguments {
            if argument.role.is_none() && self.lent.contains(&argument.expression.id()) {
                argument.role = Some(Role::Ins);
                argument.role_resolution = ArgumentRoleResolution::Inferred;
            }
        }
    }
}
