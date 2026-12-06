use crate::ast::{EnumPayload, Expr, Pattern, VariantPayload};

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// REQ-CLEAN-0001: the owned payloads that a `case dat` arm did not move are cleaned up in
    /// reverse declaration order, skipping the transferred paths.
    pub(in crate::semantic) fn register_unbound_payload_cleanup(
        &mut self,
        subject: &Expr,
        pattern: &Pattern,
    ) -> Result<(), SemanticError> {
        let Expr::Identifier { name, span } = subject else { return Ok(()) };
        let binding_index = self.binding(name, *span)?;
        let Pattern::Variant { enum_name, variant, payload, span, .. } = pattern else {
            // A wildcard branch consumes the subject without naming a variant:
            // the branch releases it by its active variant (ADR-0125).
            if matches!(pattern, Pattern::Wildcard { .. })
                && let Some(type_name) = self.binding_type_names.get(&binding_index).cloned()
                && self.type_holds_resource(&type_name)
            {
                self.register_payload_cleanup(
                    binding_index,
                    type_name.name,
                    "_".to_owned(),
                    String::new(),
                );
            }
            return Ok(());
        };
        let enum_name = self.imported_member_name(enum_name).unwrap_or(enum_name);
        let definition = self.enum_types[enum_name].clone();
        let substitution = self.enum_substitution_for_binding(binding_index, &definition)?;
        let Some(candidate) = definition.variants.iter().find(|item| item.name == *variant) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownEnumVariant {
                    enum_name: enum_name.to_owned(),
                    variant: variant.clone(),
                },
                span: *span,
            });
        };
        self.register_variant_cleanup(
            binding_index,
            enum_name,
            variant,
            candidate.payload.clone(),
            payload,
            substitution.as_ref(),
        );
        Ok(())
    }

    fn register_variant_cleanup(
        &mut self,
        binding_index: usize,
        enum_name: &str,
        variant: &str,
        candidate_payload: EnumPayload,
        payload: &VariantPayload,
        substitution: Option<&crate::semantic::TypeSubstitution>,
    ) {
        match (candidate_payload, payload) {
            (EnumPayload::Tuple(types), VariantPayload::Positional(bindings)) => self
                .register_tuple_cleanup(
                    binding_index,
                    enum_name,
                    variant,
                    types,
                    bindings,
                    substitution,
                ),
            (EnumPayload::Struct(fields), VariantPayload::Named(patterns)) => self
                .register_named_cleanup(
                    binding_index,
                    enum_name,
                    variant,
                    fields,
                    patterns,
                    substitution,
                ),
            _ => {}
        }
    }

    fn enum_substitution_for_binding(
        &self,
        binding_index: usize,
        definition: &crate::ast::EnumDef,
    ) -> Result<Option<crate::semantic::TypeSubstitution>, SemanticError> {
        let Some(type_name) = self.binding_enum_type_applications.get(&binding_index) else {
            if definition.generic_parameters.is_empty() {
                return Ok(None);
            }
            return Err(SemanticError {
                kind: SemanticErrorKind::GenericArityMismatch {
                    name: definition.name.clone(),
                    expected: definition.generic_parameters.len(),
                    found: 0,
                },
                span: definition.span,
            });
        };
        crate::semantic::TypeSubstitution::for_type(
            &definition.name,
            &definition.generic_parameters,
            &type_name.arguments,
            type_name.span,
        )
        .map(Some)
    }

    fn register_tuple_cleanup(
        &mut self,
        binding_index: usize,
        enum_name: &str,
        variant: &str,
        types: Vec<crate::ast::TypeName>,
        bindings: &[crate::ast::PatternBinding],
        substitution: Option<&crate::semantic::TypeSubstitution>,
    ) {
        for (index, (binding, ty)) in bindings.iter().zip(types).enumerate() {
            let ty = substitution.map(|substitution| substitution.apply(&ty)).unwrap_or(ty);
            if binding.name == "_" && is_owned_payload_type(self, &ty.name) {
                self.register_payload_cleanup(
                    binding_index,
                    enum_name.to_owned(),
                    variant.to_owned(),
                    index.to_string(),
                );
            }
        }
    }

    fn register_named_cleanup(
        &mut self,
        binding_index: usize,
        enum_name: &str,
        variant: &str,
        fields: Vec<crate::ast::EnumField>,
        patterns: &[crate::ast::NamedPattern],
        substitution: Option<&crate::semantic::TypeSubstitution>,
    ) {
        for pattern in patterns {
            let Some(field) = fields.iter().find(|field| field.name == pattern.name) else {
                continue;
            };
            let field_type = substitution
                .map(|substitution| substitution.apply(&field.ty))
                .unwrap_or_else(|| field.ty.clone());
            if pattern.binding.name == "_" && is_owned_payload_type(self, &field_type.name) {
                self.register_payload_cleanup(
                    binding_index,
                    enum_name.to_owned(),
                    variant.to_owned(),
                    field.name.clone(),
                );
            }
        }
    }
}

fn is_owned_payload_type(analyzer: &Analyzer, type_name: &str) -> bool {
    match crate::ast::lookup_builtin_type(type_name) {
        Some(crate::ast::BuiltinType::Int | crate::ast::BuiltinType::Bool) => false,
        Some(_) => true,
        None => {
            analyzer.struct_types.contains_key(type_name)
                || analyzer.enum_types.contains_key(type_name)
        }
    }
}
