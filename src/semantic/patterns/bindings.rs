use super::super::TypeSubstitution;
use super::super::analyzer::Analyzer;
use super::super::enums::payload_slots;
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::subjects::Subject;
use crate::ast::{EnumPayload, Pattern, PatternBinding, Role, VariantPayload};

impl Analyzer {
    pub(super) fn bind_pattern_variables(
        &mut self,
        pattern: &Pattern,
        mode: crate::ast::CaseMode,
        subject: &Subject<'_>,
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
        subject: &Subject<'_>,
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
        let declared = candidate.payload.clone();
        let given = subject.type_name.as_ref();
        for (binding, slot) in self.bound_slots(enum_name, &declared, payload, given)? {
            let Some(type_name) = slot else {
                return Err(SemanticError {
                    kind: SemanticErrorKind::EnumVariantArgumentName {
                        enum_name: enum_name.to_owned(),
                        variant: variant.to_owned(),
                        name: binding.name.clone(),
                    },
                    span: binding.span,
                });
            };
            self.bind_pattern_binding(binding, &type_name, mode, subject)?;
        }
        Ok(())
    }

    /// REQ-TYPE-0058, REQ-CG-0057: the binding of each sub-pattern that `written` writes, with
    /// the type, in the enum `subject`, of the payload slot of `declared` that the
    /// sub-pattern stands for ([`payload_slots::slots_stood_for`]); `None` for one that stands
    /// for no slot.
    fn bound_slots<'p>(
        &self,
        enum_name: &str,
        declared: &EnumPayload,
        written: &'p VariantPayload,
        subject: Option<&crate::ast::TypeName>,
    ) -> Result<Vec<(&'p PatternBinding, Option<crate::ast::TypeName>)>, SemanticError> {
        let mut slots = Vec::new();
        for (name, slot) in payload_slots::declared_slots(declared) {
            slots.push((name, self.specialize_pattern_type(enum_name, slot, subject)?));
        }
        let written = payload_slots::sub_patterns(written);
        let stood_for = self.matched_slots(&written, &slots);
        let slot_type = |place: Option<usize>| place.map(|place| slots[place].1.clone());
        Ok(written
            .iter()
            .zip(stood_for)
            .map(|(item, place)| (item.binding, slot_type(place)))
            .collect())
    }

    /// REQ-TYPE-0058: for each payload slot that `payload` declares for a variant of
    /// `enum_name`, whether it holds something in the enum `subject`. A slot whose type
    /// there is `Void` holds nothing, and a pattern writes no sub-pattern for it.
    pub(super) fn payload_slots_hold(
        &self,
        enum_name: &str,
        payload: &EnumPayload,
        subject: Option<&crate::ast::TypeName>,
    ) -> Result<Vec<bool>, SemanticError> {
        let slots: Vec<&crate::ast::TypeName> = match payload {
            EnumPayload::Unit => Vec::new(),
            EnumPayload::Tuple(types) => types.iter().collect(),
            EnumPayload::Struct(fields) => fields.iter().map(|field| &field.ty).collect(),
        };
        let holds =
            |slot| Ok(!self.specialize_pattern_type(enum_name, slot, subject)?.holds_nothing());
        slots.into_iter().map(holds).collect()
    }

    /// The type of the binding `name` introduced by `pattern` when it matches
    /// a value of the type `subject`, keeping the payload's declaration identity.
    pub(in crate::semantic) fn pattern_binding_type(
        &self,
        pattern: &Pattern,
        name: &str,
        subject: Option<&crate::ast::TypeName>,
    ) -> Option<crate::ast::TypeName> {
        let Pattern::Variant { enum_name, variant, payload, .. } = pattern else { return None };

        let candidate =
            self.enum_types.get(enum_name)?.variants.iter().find(|item| item.name == *variant)?;
        let bound = self.bound_slots(enum_name, &candidate.payload, payload, subject).ok()?;
        bound.into_iter().find(|(binding, _)| binding.name == name).and_then(|(_, slot)| slot)
    }

    /// REQ-TYPE-0039: the payload type as the enum `subject` holds it: the enum's arguments stand for its
    /// parameters, wherever the payload type names one.
    fn specialize_pattern_type(
        &self,
        enum_name: &str,
        type_name: &crate::ast::TypeName,
        subject: Option<&crate::ast::TypeName>,
    ) -> Result<crate::ast::TypeName, SemanticError> {
        let Some(application) = subject else {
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
        subject: &Subject<'_>,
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
            self.validate_derived_type(type_name)?;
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
        self.record_pattern_views(index, views, subject.expression);
        Ok(())
    }
}
