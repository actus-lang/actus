use crate::ast::{Argument, Expr, Role};
use crate::lexer::SourceSpan;

use super::VerbSignature;
use super::analyzer::Analyzer;
use super::errors::{SemanticError, SemanticErrorKind};
use super::model::{ArgumentRoleFact, ArgumentRoleSource, ReceiverCallTarget};
use super::shapes::{argument_span, integer_literal_takes_type};
use super::state::OwnershipState;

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
        span: SourceSpan,
    ) -> Result<Option<Result<(), SemanticError>>, SemanticError> {
        if is_arena_constructor(callee) {
            let type_name = resolved_type.expect(
                "internal compiler error: arena constructor reached semantic analysis unresolved",
            );
            self.validate_type_reference(type_name)?;
            if !arguments.is_empty() {
                return Ok(Some(Err(SemanticError {
                    kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                    span,
                })));
            }
            self.inferred_expression_types
                .insert(self.expression_cache_key(span), type_name.clone());
            return Ok(Some(Ok(())));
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
                return Ok(Some(Err(SemanticError {
                    kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                    span,
                })));
            }
            self.inferred_expression_types
                .insert(self.expression_cache_key(span), normalized_type_name);
            return Ok(Some(Ok(())));
        }
        if matches!(callee, "Ok" | "Err") && !self.signatures.contains_key(callee) {
            return Ok(Some(self.visit_result_constructor(callee, arguments, span)));
        }
        if !self.signatures.contains_key(callee)
            && self.visit_intrinsic_call_with_types(callee, arguments, span, generic_arguments)?
        {
            return Ok(Some(Ok(())));
        }
        Ok(None)
    }

    /// Analyses a contextual `Ok` or `Err`, built at the `Result` type that its place expects.
    /// REQ-TYPE-0057, REQ-DIAG-0031: a payload of the type `Void` holds nothing and takes no
    /// argument; one written for it is rejected (E1141).
    fn visit_result_constructor(
        &mut self,
        constructor: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(result_type) = self
            .expected_expression_type
            .clone()
            .filter(|type_name| type_name.name == "Result" && type_name.arguments.len() == 2)
        else {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnresolvedResultConstructor {
                    constructor: constructor.to_owned(),
                },
                span,
            });
        };
        let payload_type = &result_type.arguments[usize::from(constructor == "Err")];
        let holds = !payload_type.holds_nothing();
        let names = crate::semantic::enums::payload_slots::argument_names(arguments);
        let stood_for = self.judged_slots(&names, &[("0", holds)]).unwrap_or_default();
        match (arguments, stood_for.as_slice()) {
            ([], []) if !holds => {}
            ([argument], [Some(_)]) if holds => {
                self.validate_result_payload(constructor, argument, payload_type)?;
            }
            ([argument], [Some(_)]) => {
                self.visit_expression(&argument.expression)?;
                // The instance of a generic verb: see `validate_variant_argument`.
                if self.instance_gives_void {
                    return Ok(());
                }
                return Err(SemanticError {
                    kind: SemanticErrorKind::VoidPlace(
                        crate::semantic::VoidPlaceFault::SlotArgument {
                            constructor: format!("Result.{constructor}"),
                            slot: "0".to_owned(),
                        },
                    ),
                    span: argument_span(argument),
                });
            }
            _ => {
                return Err(SemanticError {
                    kind: SemanticErrorKind::WrongArgumentCount { callee: constructor.to_owned() },
                    span,
                });
            }
        }
        self.inferred_expression_types.insert(self.expression_cache_key(span), result_type);
        Ok(())
    }

    fn validate_result_payload(
        &mut self,
        constructor: &str,
        argument: &Argument,
        payload_type: &crate::ast::TypeName,
    ) -> Result<(), SemanticError> {
        self.visit_expression_with_expected(&argument.expression, Some(payload_type))?;
        let found =
            self.expression_type_name(&argument.expression).unwrap_or_else(|| "unknown".to_owned());
        let expected = super::analyzer::canonical_type_name(payload_type);
        // A view in a payload may observe the contents of a box.
        let views_box = payload_type.reference_role == Some(crate::ast::Role::Abs)
            && self.views_boxed_contents(payload_type, &argument.expression);
        let takes_literal = integer_literal_takes_type(&expected, &argument.expression);
        if found != expected && !takes_literal && !views_box {
            return Err(SemanticError {
                kind: SemanticErrorKind::TypeMismatch {
                    callee: constructor.to_owned(),
                    parameter: "payload".to_owned(),
                    expected,
                    found,
                },
                span: argument_span(argument),
            });
        }
        self.store_enum_payload(
            constructor,
            payload_type,
            &argument.expression,
            argument_span(argument),
        )
    }

    /// Analyses every argument expression against its parameter type.
    fn visit_call_arguments(
        &mut self,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
    ) -> Result<(), SemanticError> {
        for (argument, parameter_index) in arguments.iter().zip(parameter_indices) {
            let expected = Some(signature.params[*parameter_index].2.clone());
            self.visit_expression_with_expected(&argument.expression, expected.as_ref())?;
        }
        Ok(())
    }

    /// Analyses a call whose signature is known. `role_method` is the role
    /// method the call resolved to (REQ-TYPE-0012), `None` for a call of a
    /// verb.
    /// REQ-VIEW-0119
    pub(in crate::semantic) fn visit_call_with_signature(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
        signature: &VerbSignature,
        role_method: Option<&ReceiverCallTarget>,
    ) -> Result<(), SemanticError> {
        self.call_signatures.insert(self.expression_cache_key(span), signature.clone());
        self.reject_void_call_value(callee, signature, span)?;
        self.validate_effects(callee, signature, role_method, span)?;
        let discarded = std::mem::replace(&mut self.discarded_expression, false);
        let parameter_indices = self.bind_arguments(callee, signature, arguments, span)?;
        let resolved_arguments =
            self.resolve_argument_roles(callee, arguments, &parameter_indices, signature, span);
        let enclosing =
            self.begin_pending_call_loans(&resolved_arguments, &parameter_indices, signature)?;
        let visited = self.visit_call_arguments(&resolved_arguments, &parameter_indices, signature);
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
        self.validate_argument_aliases(&resolved_arguments, &parameter_indices, signature)?;
        self.validate_given_arenas(&resolved_arguments, &parameter_indices, signature)?;
        self.move_transferred_arguments(
            callee,
            &resolved_arguments,
            &parameter_indices,
            signature,
        )?;
        self.release_observed_values(&resolved_arguments, &parameter_indices, signature, span);
        self.register_call_result_views(&resolved_arguments, &parameter_indices, signature)?;
        self.reject_bits_handed_on(&resolved_arguments, &parameter_indices, signature)?;
        self.execute_exclusive_loans(
            callee,
            &resolved_arguments,
            &parameter_indices,
            signature,
            span,
        )?;
        if let Some(return_type) = &signature.return_type_name {
            self.inferred_expression_types
                .insert(self.expression_cache_key(span), return_type.clone());
        }
        self.discarded_expression = discarded;
        self.reject_discarded_result(callee, signature, span)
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

    /// REQ-OWN-0062: an explicit role is kept as written. REQ-OWN-0063: a role that cannot be proven is
    /// left omitted, so the role validation rejects the call.
    fn resolve_argument_roles(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
        call_span: SourceSpan,
    ) -> Vec<Argument> {
        arguments
            .iter()
            .zip(parameter_indices)
            .map(|(argument, parameter_index)| {
                let expected_role = &signature.params[*parameter_index].1;
                if let Some(role) = &argument.role {
                    self.record_argument_role(
                        callee,
                        &signature.params[*parameter_index].0,
                        role.clone(),
                        ArgumentRoleSource::Explicit,
                        call_span,
                        argument,
                    );
                    return argument.clone();
                }
                let inferred = self.infer_argument_role(
                    callee,
                    argument,
                    *parameter_index,
                    expected_role,
                    signature,
                );
                let Some(role) = inferred else { return argument.clone() };
                let mut resolved = argument.clone();
                resolved.role = Some(role.clone());
                resolved.role_resolution = crate::ast::ArgumentRoleResolution::Inferred;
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
    /// external call.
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
                .is_some_and(|mode| *mode != crate::ast::DispatchMode::Static)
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
        matches!(argument.expression, crate::ast::Expr::Identifier { .. })
            && self.is_borrow_argument(&argument.expression)
            && self.is_scalar_argument(&argument.expression)
    }

    /// REQ-VIEW-0084: an omitted `ins` role is inferred for an active, mutable `ins` binding only.
    /// REQ-OWN-0061: never for an aggregate or a buffer.
    fn infer_ins_argument(&self, argument: &Argument) -> bool {
        let Some(root) = self.root_binding_index(&argument.expression) else { return false };
        self.model.bindings[root].role == Role::Ins
            && matches!(argument.expression, crate::ast::Expr::Identifier { .. })
            && self
                .expression_type_name(&argument.expression)
                .is_some_and(|name| self.names_value_type(&name))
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
            &super::super::analyzer::canonical_type_name(ty),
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
