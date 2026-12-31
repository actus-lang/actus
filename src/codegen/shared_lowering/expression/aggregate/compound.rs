use crate::ast::{CompoundAssignmentOp, Expr, TypeName};
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendIntegerBinaryOp,
    BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::super::SharedExpressionProvider;
use super::super::super::errors::unsupported;
use super::super::packed::PackedField;
use super::arrays::lower_element_place;

pub(super) fn lower_field_compound_assignment(
    provider: &mut SharedExpressionProvider<'_>,
    object: &Expr,
    field: &str,
    operator: CompoundAssignmentOp,
    value: &Expr,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let base = super::fields::lower_object(provider, object, span, instructions)?;
    let type_name = provider.nominal_type(base).cloned().ok_or_else(|| {
        unsupported(span, "aggregate field compound assignment has no nominal type")
    })?;
    let aggregate_layout = provider
        .layouts
        .layout_for(&type_name)
        .ok_or_else(|| unsupported(span, "aggregate base has no neutral layout"))?;
    if let Some(packed) = PackedField::of(provider, base, (&type_name, field), span) {
        let current = packed.read(provider, instructions);
        let result = lower_change(provider, (operator, value), current, span, instructions)?;
        return packed.write(provider, result, instructions);
    }
    lower_plain_field_compound_assignment(
        provider,
        base,
        &type_name,
        field,
        operator,
        value,
        aggregate_layout,
        span,
        instructions,
    )
}

fn lower_plain_field_compound_assignment(
    provider: &mut SharedExpressionProvider<'_>,
    base: BackendValueId,
    type_name: &TypeName,
    field: &str,
    operator: CompoundAssignmentOp,
    value: &Expr,
    aggregate_layout: crate::codegen::BackendLayout,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let metadata = provider.layouts.field_for(type_name, field).ok_or_else(|| {
        unsupported(span, format!("aggregate field `{field}` has no neutral layout"))
    })?;
    let ty = if metadata.indirect {
        BackendValueType::Pointer
    } else {
        super::super::super::scalar_types::backend_value_type(provider.layouts, &metadata.ty)
            .ok_or_else(|| unsupported(span, "aggregate field type has no neutral layout"))?
    };
    let current = provider.allocate();
    provider.remember_value(current, ty);
    instructions.push(BackendInstruction::AggregateFieldLoad {
        result: current,
        base,
        aggregate_layout,
        offset: metadata.offset,
        field_layout: metadata.layout,
        ty,
        span,
    });
    let value = provider.lower_expression(value, instructions)?;
    let value =
        super::super::state::coerce_value_to_type(provider, value, Some(ty), span, instructions)?;
    let value_ty = provider
        .value_type(value)
        .ok_or_else(|| unsupported(span, "aggregate field value type is unavailable"))?;
    if value_ty != ty {
        return Err(unsupported(span, "aggregate field compound assignment type mismatch"));
    }
    let result = provider.lower_integer_binary(
        BackendIntegerBinaryOp::from_compound(operator),
        current,
        value,
        span,
        instructions,
    )?;
    instructions.push(BackendInstruction::AggregateFieldStore {
        base,
        aggregate_layout,
        offset: metadata.offset,
        field_layout: metadata.layout,
        value: result,
        ty,
        span,
    });
    Ok(())
}

pub(in crate::codegen::shared_lowering::expression) fn lower_array_element_compound_assignment(
    provider: &mut SharedExpressionProvider<'_>,
    (collection, index): (&Expr, &Expr),
    (operator, value): (CompoundAssignmentOp, &Expr),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let place = lower_element_place(provider, (collection, index), span, instructions)?;
    let current = place.read(provider, span, instructions)?;
    let result = lower_change(provider, (operator, value), current, span, instructions)?;
    place.write(provider, result, span, instructions)
}

/// What the compound assignment `operator` makes of `current`, the number that the place holds.
fn lower_change(
    provider: &mut SharedExpressionProvider<'_>,
    (operator, value): (CompoundAssignmentOp, &Expr),
    current: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let ty = provider.value_type(current);
    let value = provider.lower_expression(value, instructions)?;
    let value = super::super::state::coerce_value_to_type(provider, value, ty, span, instructions)?;
    if provider.value_type(value) != ty {
        return Err(unsupported(span, "compound assignment type mismatch"));
    }
    let operation = BackendIntegerBinaryOp::from_compound(operator);
    provider.lower_integer_binary(operation, current, value, span, instructions)
}
