use crate::ast::{Argument, Expr, Role};
use crate::lexer::SourceSpan;

use super::VerbSignature;
use super::analyzer::{Analyzer, JudgedNode};
use super::errors::{SemanticError, SemanticErrorKind};
use super::shapes::argument_span;
use super::state::OwnershipState;
use crate::semantic::expression_types::{Handed, NodeYield, handed_value};
use crate::semantic::resolutions::{LanguageAction, NamedCallee};

use super::paths::{format_field_path, paths_overlap, root_binding};

impl Analyzer {
    pub(in crate::semantic) fn ensure_field_access_readable(
        &self,
        object: &Expr,
        field: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some((name, object_span)) = root_binding(object) else { return Ok(()) };
        let index = self.binding(name, object_span)?;
        self.ensure_arena_alive(index, name, span)?;
        let field_path = format_field_path(object, field);
        match &self.model.bindings[index].ownership {
            OwnershipState::Active => Ok(()),
            // Moves are tracked per field path (ADR-0016, ADR-0046 2.2): only a
            // path that overlaps a moved one is unusable; disjoint fields stay.
            OwnershipState::PartiallyMoved { fields }
                if !fields.iter().any(|moved| paths_overlap(moved, &field_path)) =>
            {
                Ok(())
            }
            OwnershipState::PartiallyMoved { .. } | OwnershipState::Moved => {
                Err(SemanticError { kind: self.use_after_move(index), span })
            }
            OwnershipState::Dropped => Err(SemanticError {
                kind: SemanticErrorKind::UseAfterDrop { name: name.clone() },
                span,
            }),
        }
    }

    pub(super) fn visit_special_call(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        resolved_type: Option<&crate::ast::TypeName>,
        generic_arguments: &[crate::ast::TypeName],
        call: JudgedNode,
    ) -> Result<Option<Handed>, SemanticError> {
        let span = call.span;
        if is_arena_constructor(callee) {
            let type_name = resolved_type.expect(
                "internal compiler error: arena constructor reached semantic analysis unresolved",
            );
            self.validate_type_reference(type_name)?;
            if !arguments.is_empty() {
                return Err(SemanticError {
                    kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                    span,
                });
            }
            self.record_action(call.id, LanguageAction::MakeArena, &[], arguments);
            return Ok(Some(handed_value(type_name)));
        }
        if is_array_constructor(callee) {
            let mut normalized_type_name = resolved_type.cloned().expect(
                "internal compiler error: array constructor reached semantic analysis unresolved",
            );
            self.normalize_array_capacities(&mut normalized_type_name)?;
            self.validate_written_elements(&normalized_type_name)?;
            self.validate_zeroed_elements(&normalized_type_name, span)?;
            self.record_held_type(&normalized_type_name)?;
            if !arguments.is_empty() {
                return Err(SemanticError {
                    kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                    span,
                });
            }
            self.record_action(call.id, LanguageAction::MakeArray, &[], arguments);
            return Ok(Some(handed_value(&normalized_type_name)));
        }
        if self.signatures.contains_key(callee) {
            return Ok(None);
        }
        self.visit_intrinsic_call_with_types(callee, arguments, call, generic_arguments)
    }

    /// Analyses every argument expression against its parameter type, without the first `judged`
    /// arguments, which are analysed already.
    fn visit_call_arguments(
        &mut self,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
        judged: usize,
    ) -> Result<(), SemanticError> {
        for (argument, parameter_index) in arguments.iter().zip(parameter_indices).skip(judged) {
            let (_, role, expected) = &signature.params[*parameter_index];
            self.visit_expression_with_expected(&argument.expression, Some(expected))?;
            // The owner that is handed over leaves the value it was a part of where it is read.
            if matches!(role, Role::Dat | Role::Erg) && self.reads_fresh_value(&argument.expression)
            {
                self.end_views_left_behind(&argument.expression);
            }
        }
        Ok(())
    }

    /// Analyses the call `call` of `named`, which its arguments and the name `callee` were resolved
    /// to. REQ-CG-0090: what the call names is recorded when the arguments are bound to the
    /// parameters, before one of them is judged.
    /// REQ-VIEW-0119
    pub(in crate::semantic) fn visit_call_of(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        call: JudgedNode,
        named: &NamedCallee,
    ) -> Result<Handed, SemanticError> {
        let span = call.span;
        let NamedCallee { signature, role_method, .. } = named;
        let role_method = role_method.as_ref();
        self.nodes.call_signatures.insert(call.id, signature.clone());
        self.reject_void_call_value(callee, signature, span)?;
        self.validate_effects(callee, signature, role_method.map(|called| &called.target), span)?;
        let discarded = std::mem::replace(&mut self.discarded_expression, false);
        let parameter_indices = self.bind_arguments(callee, signature, arguments, span)?;
        if let Some(callee) = &named.callee {
            self.record_callee(call.id, callee.clone(), parameter_indices.clone());
        }
        let resolved_arguments = self.resolve_argument_roles(
            callee,
            arguments,
            &parameter_indices,
            (signature, role_method.is_some()),
            span,
        );
        let enclosing =
            self.begin_pending_call_loans(&resolved_arguments, &parameter_indices, signature)?;
        let judged = usize::from(role_method.is_some_and(|called| called.receiver_judged));
        let visited =
            self.visit_call_arguments(&resolved_arguments, &parameter_indices, signature, judged);
        self.end_pending_call_loans(enclosing);
        visited?;
        // The call takes its participants when it acts, after its last argument.
        for argument in &resolved_arguments {
            self.ensure_participants_alive(&argument.expression)?;
        }
        for (argument, parameter_index) in resolved_arguments.iter().zip(&parameter_indices) {
            self.validate_call_argument(callee, argument, *parameter_index, signature)?;
            self.record_lent_contents(argument, &signature.params[*parameter_index]);
        }
        self.act_on_participants(callee, &resolved_arguments, &parameter_indices, signature, span)?;
        let handed = match &signature.return_type_name {
            Some(result) => handed_value(&signature.held_result(result.clone())),
            None => Some(NodeYield::Nothing),
        };
        self.discarded_expression = discarded;
        self.reject_discarded_result(callee, signature, span)?;
        Ok(handed)
    }

    /// What the call of `callee`, whose arguments were judged, does to its participants: it takes
    /// the ones that it is given, observes the others and gives back the ones that it is lent.
    fn act_on_participants(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.validate_argument_aliases(arguments, parameter_indices, signature)?;
        self.validate_given_arenas(arguments, parameter_indices, signature)?;
        self.move_transferred_arguments(callee, arguments, parameter_indices, signature)?;
        self.release_observed_values(arguments, parameter_indices, signature, span);
        self.register_call_result_views(arguments, parameter_indices, signature)?;
        self.reject_bits_handed_on(arguments, parameter_indices, signature)?;
        self.execute_exclusive_loans(callee, arguments, parameter_indices, signature, span)
    }

    /// A statement does not discard the result of a verb that says it must be used.
    fn reject_discarded_result(
        &self,
        callee: &str,
        signature: &VerbSignature,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        match &signature.must_use {
            Some(reason) if self.discarded_expression && !self.expression_value_consumed => {
                Err(SemanticError {
                    kind: SemanticErrorKind::MustUseIgnored {
                        callee: callee.to_owned(),
                        reason: reason.clone(),
                    },
                    span,
                })
            }
            _ => Ok(()),
        }
    }

    pub(super) fn validate_call_argument(
        &self,
        callee: &str,
        argument: &Argument,
        parameter_index: usize,
        signature: &VerbSignature,
    ) -> Result<(), SemanticError> {
        let (_, role, ty) = &signature.params[parameter_index];
        self.validate_call_role(callee, argument, parameter_index, signature, role)?;
        if self.lends_boxed_contents(role, ty, &argument.expression) {
            return Ok(());
        }
        self.validate_argument_type(
            callee,
            &signature.params[parameter_index].0,
            ty,
            signature.dynamic_params[parameter_index],
            &argument.expression,
        )
    }

    /// REQ-VIEW-0048: the call-site role must agree with the declared parameter role.
    fn validate_call_role(
        &self,
        callee: &str,
        argument: &Argument,
        parameter_index: usize,
        signature: &VerbSignature,
        role: &Role,
    ) -> Result<(), SemanticError> {
        let parameter = &signature.params[parameter_index].0;
        if self.is_value_argument_or_written(callee, parameter, role, argument)? {
            return Ok(());
        }
        if !call_role_matches(role, argument) {
            return Err(invalid_call_role(callee, parameter_index, argument, signature));
        }
        self.validate_explicit_owner_view(callee, argument, parameter_index, signature, role)
    }

    pub(in crate::semantic) fn mark_reachable_performance(
        &mut self,
        target_type: &str,
        method: &str,
        role_name: &str,
    ) {
        self.reachable_performances.insert(super::model::ReachablePerformance {
            role_name: role_name.to_owned(),
            target_type: target_type.to_owned(),
            method_name: method.to_owned(),
        });
    }
}

fn call_role_matches(role: &Role, argument: &Argument) -> bool {
    !(*role == Role::Ins && argument.role != Some(Role::Ins))
        && !argument.role.as_ref().is_some_and(|actual| actual != role)
}

fn invalid_call_role(
    callee: &str,
    parameter_index: usize,
    argument: &Argument,
    signature: &VerbSignature,
) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::InvalidArgumentRole {
            callee: callee.to_owned(),
            parameter: signature.params[parameter_index].0.clone(),
        },
        span: argument_span(argument),
    }
}

fn is_arena_constructor(callee: &str) -> bool {
    callee.starts_with("Arena[")
}

fn is_array_constructor(callee: &str) -> bool {
    callee.starts_with("Array[")
}
