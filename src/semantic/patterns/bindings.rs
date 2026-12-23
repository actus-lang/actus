use super::super::TypeSubstitution;
use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};
use crate::ast::{EnumPayload, Expr, Pattern, PatternBinding, Role, VariantPayload};

impl Analyzer {
    pub(super) fn bind_pattern_variables(
        &mut self,
        pattern: &Pattern,
        mode: crate::ast::CaseMode,
        subject: &Expr,
    ) -> Result<(), SemanticError> {
        match pattern {
            Pattern::Variant { enum_name, variant, payload, span, .. } => {
                self.bind_variant_pattern(enum_name, variant, payload, *span, mode, subject)
            }
            Pattern::Literal { .. } | Pattern::Wildcard { .. } => Ok(()),
        }
    }

    fn bind_variant_pattern(
        &mut self,
        enum_name: &str,
        variant: &str,
        payload: &VariantPayload,
        span: crate::lexer::SourceSpan,
        mode: crate::ast::CaseMode,
        subject: &Expr,
    ) -> Result<(), SemanticError> {
        let Some(definition) = self.enum_types.get(enum_name) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownType { name: enum_name.to_owned() },
                span,
            });
        };
        let Some(candidate) = definition.variants.iter().find(|item| item.name == variant) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownEnumVariant {
                    enum_name: enum_name.to_owned(),
                    variant: variant.to_owned(),
                },
                span,
            });
        };
        match (candidate.payload.clone(), payload) {
            (EnumPayload::Tuple(types), VariantPayload::Positional(bindings)) => {
                self.bind_tuple_pattern(enum_name, types, bindings, mode, subject)
            }
            (EnumPayload::Struct(fields), VariantPayload::Named(patterns)) => {
                self.bind_named_pattern(enum_name, variant, fields, patterns, mode, subject)
            }
            _ => Ok(()),
        }
    }

    fn bind_tuple_pattern(
        &mut self,
        enum_name: &str,
        types: Vec<crate::ast::TypeName>,
        bindings: &[crate::ast::PatternBinding],
        mode: crate::ast::CaseMode,
        subject: &Expr,
    ) -> Result<(), SemanticError> {
        for (binding, ty) in bindings.iter().zip(types) {
            let type_name = self.specialize_pattern_type(enum_name, &ty, subject)?;
            self.bind_pattern_binding(binding, &type_name, mode, subject)?;
        }
        Ok(())
    }

    fn bind_named_pattern(
        &mut self,
        enum_name: &str,
        variant: &str,
        fields: Vec<crate::ast::EnumField>,
        patterns: &[crate::ast::NamedPattern],
        mode: crate::ast::CaseMode,
        subject: &Expr,
    ) -> Result<(), SemanticError> {
        for pattern in patterns {
            let Some(field) = fields.iter().find(|field| field.name == pattern.name) else {
                return Err(SemanticError {
                    kind: SemanticErrorKind::EnumVariantArgumentName {
                        enum_name: enum_name.to_owned(),
                        variant: variant.to_owned(),
                        name: pattern.name.clone(),
                    },
                    span: pattern.span,
                });
            };
            let type_name = self.specialize_pattern_type(enum_name, &field.ty, subject)?;
            self.bind_pattern_binding(&pattern.binding, &type_name, mode, subject)?;
        }
        Ok(())
    }

    /// The type of the binding `name` introduced by `pattern` when it matches
    /// `subject`, keeping the payload's declaration identity.
    pub(in crate::semantic) fn pattern_binding_type(
        &self,
        pattern: &Pattern,
        name: &str,
        subject: &Expr,
    ) -> Option<crate::ast::TypeName> {
        let Pattern::Variant { enum_name, variant, payload, .. } = pattern else { return None };

        let candidate =
            self.enum_types.get(enum_name)?.variants.iter().find(|item| item.name == *variant)?;
        let declared = match (&candidate.payload, payload) {
            (EnumPayload::Tuple(types), VariantPayload::Positional(bindings)) => bindings
                .iter()
                .zip(types)
                .find_map(|(binding, ty)| (binding.name == name).then_some(ty)),
            (EnumPayload::Struct(fields), VariantPayload::Named(patterns)) => {
                patterns.iter().find(|item| item.binding.name == name).and_then(|item| {
                    fields.iter().find(|field| field.name == item.name).map(|field| &field.ty)
                })
            }
            _ => None,
        }?;
        self.specialize_pattern_type(enum_name, declared, subject).ok()
    }

    /// REQ-TYPE-0039: the payload type as the enum of `subject` holds it: the enum's arguments stand for its
    /// parameters, wherever the payload type names one.
    fn specialize_pattern_type(
        &self,
        enum_name: &str,
        type_name: &crate::ast::TypeName,
        subject: &Expr,
    ) -> Result<crate::ast::TypeName, SemanticError> {
        let Some(application) = self.resolved_type_name(subject) else {
            return Ok(type_name.clone());
        };
        let parameters = &self.enum_types[enum_name].generic_parameters;
        if parameters.is_empty() {
            return Ok(type_name.clone());
        }
        let substitution = TypeSubstitution::for_type(
            &application.name,
            parameters,
            &application.arguments,
            application.span,
        )?;
        Ok(substitution.apply(type_name))
    }

    /// REQ-VIEW-0112: a payload that is a view is bound as one, in the role `abs`.
    /// REQ-CG-0052: the binding is recorded with the type of the payload, held by its role.
    fn bind_pattern_binding(
        &mut self,
        binding: &PatternBinding,
        type_name: &crate::ast::TypeName,
        mode: crate::ast::CaseMode,
        subject: &Expr,
    ) -> Result<(), SemanticError> {
        // A payload that is a view is observed, whatever the `case` does with its subject.
        let views = type_name.reference_role.is_some();
        let type_name = &crate::ast::TypeName { reference_role: None, ..type_name.clone() };
        let role = match mode {
            crate::ast::CaseMode::Dat if !views => Role::Dat,
            _ => Role::Abs,
        };
        // The binding receives the payload in this role, also when it has no name.
        self.record_participant(binding.id, &role, Some(type_name), false);
        if binding.name == "_" {
            return Ok(());
        }
        let is_generic_payload = self.enum_types.values().any(|definition| {
            definition.generic_parameters.iter().any(|parameter| parameter.name == type_name.name)
        });
        if !self.is_generic_parameter(&type_name.name) && !is_generic_payload {
            self.validate_type_reference(type_name)?;
        }
        self.bind(
            role,
            binding.name.clone(),
            crate::ast::lookup_builtin_type(&type_name.name),
            binding.span,
        )?;
        let index = self.binding(&binding.name, binding.span)?;
        self.binding_type_names.insert(index, type_name.clone());
        if self.struct_types.contains_key(&type_name.name) {
            self.binding_struct_types.insert(index, type_name.clone());
            self.binding_struct_type_names.insert(index, type_name.clone());
        }
        if self.enum_types.contains_key(&type_name.name) {
            self.binding_enum_types.insert(index, type_name.clone());
            if !type_name.arguments.is_empty() {
                self.binding_enum_type_applications.insert(index, type_name.clone());
            }
        }
        self.record_pattern_views(index, views, subject);
        Ok(())
    }
}
