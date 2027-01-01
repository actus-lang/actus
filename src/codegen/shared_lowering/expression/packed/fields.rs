//! A field of a pack that is one number.

use super::super::SharedExpressionProvider;
use crate::ast::TypeName;
use crate::codegen::shared_lowering::bodies::PackedNumber;
use crate::codegen::shared_lowering::errors::unsupported;
use crate::codegen::{BackendContractError, BackendInstruction, BackendValueId, BackendValueType};
use crate::lexer::SourceSpan;

/// A number in the bits of the pack at `base`.
pub(in crate::codegen::shared_lowering::expression) struct PackedField(PackedNumber);

impl PackedField {
    /// The field `name` of the value `base`, when that is a pack and the field is a number.
    pub(in crate::codegen::shared_lowering::expression) fn of(
        provider: &SharedExpressionProvider<'_>,
        base: BackendValueId,
        (type_name, name): (&TypeName, &str),
        span: SourceSpan,
    ) -> Option<Self> {
        let field = provider.layouts.packed_field_for(type_name, name)?;
        (field.ty.name != "Array").then_some(Self(PackedNumber { base, field, span }))
    }

    pub(in crate::codegen::shared_lowering::expression) fn ty(&self) -> BackendValueType {
        self.0.field.scalar_ty
    }

    /// REQ-CG-0070, REQ-CG-0075
    pub(in crate::codegen::shared_lowering::expression) fn read(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BackendValueId {
        self.0.read(provider, instructions)
    }

    /// Writes `value`, whose number is converted to the type of the field where it is received.
    /// REQ-CG-0070, REQ-CG-0075
    pub(in crate::codegen::shared_lowering::expression) fn write(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        value: BackendValueId,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        let (ty, span) = (self.ty(), self.0.span);
        let value = super::super::state::coerce_value_to_type(
            provider,
            value,
            Some(ty),
            span,
            instructions,
        )?;
        if provider.value_type(value) != Some(ty) {
            return Err(unsupported(span, "pack field assignment type mismatch"));
        }
        self.0.write(provider, value, instructions);
        Ok(())
    }
}
