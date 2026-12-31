use crate::ast::{EnumPayload, Expr, NodeId, Pattern, VariantPayload};

use crate::semantic::analyzer::Analyzer;
use crate::semantic::enums::payload_slots;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// REQ-CLEAN-0001: the owned payloads that a `case dat` arm did not move are cleaned up in
    /// reverse declaration order, skipping the transferred paths.
    pub(in crate::semantic) fn register_unbound_payload_cleanup(
        &mut self,
        subject: &Expr,
        pattern: &Pattern,
    ) -> Result<(), SemanticError> {
        let Expr::Identifier { name, span, .. } = subject else { return Ok(()) };
        let binding_index = self.binding(name, *span)?;
        let type_name = self.binding_type_names.get(&binding_index).cloned();
        let ends_by_contract = type_name.as_ref().is_some_and(|ty| self.has_drop_contract(ty));
        if ends_by_contract && let Some(type_name) = &type_name {
            self.ensure_arm_keeps_whole(name, type_name, pattern)?;
        }
        // A wildcard branch consumes the subject without naming a variant: the branch releases it
        // by its active variant (ADR-0125). So does a branch that leaves an owner with a drop
        // contract whole, since the contract takes the whole owner.
        if (ends_by_contract || matches!(pattern, Pattern::Wildcard { .. }))
            && let Some(type_name) = type_name
            && self.type_owns_released_resource(&type_name)
        {
            let whole = ("_".to_owned(), String::new());
            self.register_payload_cleanup(binding_index, type_name.name, whole.0, whole.1);
            return Ok(());
        }
        let Pattern::Variant { enum_name, variant, payload, span, id, .. } = pattern else {
            return Ok(());
        };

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
            (*id, payload),
            substitution.as_ref(),
        );
        Ok(())
    }

    /// REQ-TYPE-0058, REQ-CG-0092: a sub-pattern stands for the payload slot that the record of
    /// the pattern gives it, and a released payload is named by its slot: the name of a field, or
    /// the place of a positional slot.
    fn register_variant_cleanup(
        &mut self,
        binding_index: usize,
        enum_name: &str,
        variant: &str,
        candidate_payload: EnumPayload,
        (pattern, payload): (NodeId, &VariantPayload),
        substitution: Option<&crate::semantic::TypeSubstitution>,
    ) {
        let apply = |ty: &crate::ast::TypeName| match substitution {
            Some(substitution) => substitution.apply(ty),
            None => ty.clone(),
        };
        let declared = payload_slots::declared_slots(&candidate_payload);
        let slots = declared.into_iter().map(|(name, slot)| (name, apply(slot)));
        let slots = slots.collect::<Vec<_>>();
        let written = payload_slots::sub_patterns(payload);
        let stood_for = self.resolved_slots(pattern).unwrap_or_default().to_vec();
        for (item, place) in written.iter().zip(stood_for) {
            let (slot, ty) = &slots[place];
            if item.binding.name == "_" && self.type_owns_released_resource(ty) {
                self.register_payload_cleanup(
                    binding_index,
                    enum_name.to_owned(),
                    variant.to_owned(),
                    slot.clone(),
                );
            }
        }
    }

    fn enum_substitution_for_binding(
        &self,
        binding_index: usize,
        definition: &crate::ast::EnumDef,
    ) -> Result<Option<crate::semantic::TypeSubstitution>, SemanticError> {
        if definition.generic_parameters.is_empty() {
            return Ok(None);
        }
        let type_name = &self.binding_type_names[&binding_index];
        crate::semantic::TypeSubstitution::for_type(
            &definition.name,
            &definition.generic_parameters,
            &type_name.arguments,
            type_name.span,
        )
        .map(Some)
    }
}
