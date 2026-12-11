use crate::ast::{VerbDecl, lookup_builtin_type};

use super::super::analyzer::Analyzer;
use super::super::errors::{RealtimeError, SemanticError, SemanticErrorKind};
use super::type_contains_float;
use super::validation::block_guarantees_return;

impl Analyzer {
    pub(super) fn analyze_verb_body(&mut self, verb: &VerbDecl) -> Result<(), SemanticError> {
        self.next_expression_scope += 1;
        self.current_expression_scope = self.next_expression_scope;
        self.configure_return_state(verb);
        self.validate_restricted_float_signature(verb)?;
        self.initialize_origin_parameter_map(&verb.params);
        self.begin_verb_cleanup(&verb.name, verb.span);
        self.unhandled_candidates.clear();
        self.used_bindings.get_mut().clear();
        self.receiver_call_signatures.clear();
        self.enter_scope(verb.body.span);
        self.bind_parameters(&verb.params)?;
        self.visit_block(&verb.body)?;
        self.validate_bounded_contract(verb)?;
        self.validate_missing_return(verb)?;
        self.reject_unused_unhandled()?;
        self.leave_scope();
        self.end_verb_cleanup();
        Ok(())
    }

    fn configure_return_state(&mut self, verb: &VerbDecl) {
        self.current_effects = verb
            .metadata
            .iter()
            .filter_map(|attribute| match attribute {
                crate::ast::MetaAttribute::Effect(effect) => Some(*effect),
                _ => None,
            })
            .collect();
        self.current_capabilities = verb
            .metadata
            .iter()
            .filter_map(|attribute| match attribute {
                crate::ast::MetaAttribute::Capability(capability) => Some(*capability),
                _ => None,
            })
            .collect();
        self.current_deterministic = verb
            .metadata
            .iter()
            .any(|attribute| matches!(attribute, crate::ast::MetaAttribute::Deterministic));
        self.current_realtime = verb
            .metadata
            .iter()
            .any(|attribute| matches!(attribute, crate::ast::MetaAttribute::Realtime));
        self.current_bounded = verb.metadata.iter().find_map(|attribute| match attribute {
            crate::ast::MetaAttribute::Bounded(contract) => Some(contract.clone()),
            _ => None,
        });
        self.current_verb_name = Some(verb.name.clone());
        self.current_return_access =
            verb.return_type.as_ref().map(|return_type| return_type.access);
        self.current_return_type_name = verb
            .return_type
            .as_ref()
            .map(|return_type| self.normalize_imported_type_name(&return_type.ty));
        self.current_return_type = self.current_return_type_name.as_ref().and_then(|type_name| {
            matches!(
                type_name.resolved.as_ref(),
                Some(identity) if matches!(identity.identity(), crate::ast::DeclarationIdentity::Builtin { .. })
            )
            .then(|| lookup_builtin_type(&type_name.name))
            .flatten()
        });
        self.current_return_is_builtin_result =
            self.current_return_type_name.as_ref().is_some_and(|type_name| {
                matches!(
                    type_name.resolved.as_ref(),
                    Some(identity)
                        if matches!(identity.identity(), crate::ast::DeclarationIdentity::Builtin { name } if name == "Result")
                )
            });
    }

    pub(super) fn validate_restricted_float_signature(
        &self,
        verb: &VerbDecl,
    ) -> Result<(), SemanticError> {
        if !self.current_realtime && !self.current_deterministic {
            return Ok(());
        }
        if let Some(parameter) =
            verb.params.iter().find(|parameter| type_contains_float(&parameter.ty))
        {
            return Err(SemanticError { kind: self.floating_point_error(), span: parameter.span });
        }
        if let Some(return_type) = &verb.return_type
            && type_contains_float(&return_type.ty)
        {
            return Err(SemanticError {
                kind: self.floating_point_error(),
                span: return_type.span,
            });
        }
        Ok(())
    }

    fn floating_point_error(&self) -> SemanticErrorKind {
        if self.current_deterministic {
            SemanticErrorKind::DeterministicFloatingPoint
        } else {
            SemanticErrorKind::Realtime(RealtimeError::FloatingPoint)
        }
    }

    fn bind_parameters(&mut self, parameters: &[crate::ast::Param]) -> Result<(), SemanticError> {
        for parameter in parameters {
            let parameter_type = self.normalize_imported_type_name(&parameter.ty);
            let ty = lookup_builtin_type(&parameter_type.name);
            self.bind(parameter.role.clone(), parameter.name.clone(), ty, parameter.span)?;
            let index = self.binding(&parameter.name, parameter.span)?;
            self.binding_type_names.insert(index, parameter_type.clone());
            self.parameter_bindings.insert(index);
            if matches!(
                parameter.role,
                crate::ast::Role::Erg | crate::ast::Role::Dat | crate::ast::Role::Ins
            ) {
                // An arena parameter is a lexical arena of the callee (ADR-0030).
                self.record_arena_binding(index);
            }
            if parameter.dispatch == crate::ast::DispatchMode::Dynamic {
                let index = self.binding(&parameter.name, parameter.span)?;
                self.binding_dynamic_roles.insert(index, parameter.ty.name.clone());
            }
            if matches!(parameter.role, crate::ast::Role::Erg | crate::ast::Role::Dat)
                && self.type_holds_view(&parameter_type)
            {
                self.binding_held_views.insert(index, vec![super::super::model::Origin::Unknown]);
            }
            self.record_struct_binding(&parameter.name, &parameter_type, parameter.span)?;
            self.record_enum_binding(&parameter.name, &parameter_type, parameter.span)?;
            if let Ok(index) = self.binding(&parameter.name, parameter.span)
                && let Some(parameter_index) = self.current_abs_origins.get(&parameter.name)
            {
                self.binding_origins.insert(
                    index,
                    super::super::model::Origin::AbsParameter { parameter_index: *parameter_index },
                );
            }
        }
        Ok(())
    }

    fn validate_missing_return(&self, verb: &VerbDecl) -> Result<(), SemanticError> {
        let requires_return_value =
            self.current_return_type.is_some() || self.current_return_is_builtin_result;
        if requires_return_value && !block_guarantees_return(&verb.body) {
            return Err(SemanticError {
                kind: SemanticErrorKind::MissingReturnValue,
                span: verb.body.span,
            });
        }
        Ok(())
    }
}
