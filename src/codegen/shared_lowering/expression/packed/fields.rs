//! A field of a pack that is one number.

use super::super::SharedExpressionProvider;
use super::bits::{BitRun, Position};
use crate::ast::TypeName;
use crate::codegen::BackendExpressionProvider;
use crate::codegen::shared_lowering::errors::unsupported;
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendLayout, BackendPackedFieldLayout,
    BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;

/// A number in the bits of the pack at `base`.
pub(in crate::codegen::shared_lowering::expression) struct PackedField {
    base: BackendValueId,
    field: BackendPackedFieldLayout,
    span: SourceSpan,
}

impl PackedField {
    /// The field `name` of the value `base`, when that is a pack and the field is a number.
    pub(in crate::codegen::shared_lowering::expression) fn of(
        provider: &SharedExpressionProvider<'_>,
        base: BackendValueId,
        (type_name, name): (&TypeName, &str),
        span: SourceSpan,
    ) -> Option<Self> {
        let field = provider.layouts.packed_field_for(type_name, name)?;
        (field.ty.name != "Array").then_some(Self { base, field, span })
    }

    pub(in crate::codegen::shared_lowering::expression) fn ty(&self) -> BackendValueType {
        self.field.scalar_ty
    }

    /// REQ-CG-0070, REQ-CG-0075
    pub(in crate::codegen::shared_lowering::expression) fn read(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BackendValueId {
        let Some(storage) = self.whole_storage() else {
            return self.bits().read(provider, instructions);
        };
        let result = provider.allocate_value(self.ty());
        instructions.push(BackendInstruction::PackedFieldLoad {
            result,
            base: self.base,
            aggregate_layout: storage,
            storage_layout: storage,
            bit_offset: self.field.bit_offset,
            width: self.field.width,
            big_endian: self.field.big_endian,
            ty: self.ty(),
            span: self.span,
        });
        result
    }

    /// Writes `value`, whose number is converted to the type of the field where it is received.
    /// REQ-CG-0070, REQ-CG-0075
    pub(in crate::codegen::shared_lowering::expression) fn write(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        value: BackendValueId,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        let (ty, span) = (self.ty(), self.span);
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
        let Some(storage) = self.whole_storage() else {
            self.bits().write(provider, value, instructions);
            return Ok(());
        };
        instructions.push(BackendInstruction::PackedFieldStore {
            base: self.base,
            aggregate_layout: storage,
            storage_layout: storage,
            bit_offset: self.field.bit_offset,
            width: self.field.width,
            big_endian: self.field.big_endian,
            value,
            ty,
            span,
        });
        Ok(())
    }

    /// The storage, when it is one machine word, which one access reads or writes as a whole.
    fn whole_storage(&self) -> Option<BackendLayout> {
        matches!(self.field.storage.size, 1 | 2 | 4 | 8).then_some(self.field.storage)
    }

    fn bits(&self) -> BitRun {
        BitRun {
            base: self.base,
            storage: self.field.storage,
            big_endian: self.field.big_endian,
            position: Position::Known(u32::from(self.field.bit_offset)),
            width: self.field.width,
            ty: self.field.scalar_ty,
            span: self.span,
        }
    }
}
