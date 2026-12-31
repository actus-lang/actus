use crate::ast::{Expr, TypeName};
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendValueId,
    BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::super::SharedExpressionProvider;
use super::super::super::errors::unsupported;
use super::super::super::scalar_types::slot_types;
use super::super::heap_blocks::read_view_header;
use super::super::packed::{PackedArray, PackedField};

/// What an expression names.
pub(in crate::codegen::shared_lowering::expression) enum Place {
    Value(BackendValueId),
    /// The array field of a pack: its elements are bits of the storage, not an array in memory.
    PackedArray(Box<PackedArray>),
}

/// The value of `expression`, or the array field of a pack that it names.
pub(in crate::codegen::shared_lowering::expression) fn lower_place(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Place, BackendContractError> {
    let after = super::super::dispatch::after_expression;
    match expression {
        Expr::Grouping { expression: inner, .. } | Expr::Borrow { expression: inner, .. } => {
            match lower_place(provider, inner, instructions)? {
                Place::Value(value) => {
                    after(provider, expression, value, instructions).map(Place::Value)
                }
                packed => Ok(packed),
            }
        }
        Expr::FieldAccess { object, field, span, .. } => {
            let base = lower_object(provider, object, *span, instructions)?;
            if PackedArray::of(provider, base, field, *span).is_none() {
                let value = read_field(provider, base, field, *span, instructions)?;
                return after(provider, expression, value, instructions).map(Place::Value);
            }
            // A pack that no binding holds is read out of its holder before that ends.
            let base = after(provider, expression, base, instructions)?;
            PackedArray::of(provider, base, field, *span)
                .map(|array| Place::PackedArray(Box::new(array)))
                .ok_or_else(|| unsupported(*span, "a pack lost its type"))
        }
        _ => provider.lower_expression(expression, instructions).map(Place::Value),
    }
}

pub(super) fn lower_field_access_expression(
    provider: &mut SharedExpressionProvider<'_>,
    object: &Expr,
    field: &str,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let base = lower_object(provider, object, span, instructions)?;
    read_field(provider, base, field, span, instructions)
}

/// The field `field` of the value `base`.
pub(in crate::codegen::shared_lowering::expression) fn read_field(
    provider: &mut SharedExpressionProvider<'_>,
    base: BackendValueId,
    field: &str,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let type_name = field_type_name(provider, base, span)?;
    if let Some(packed) = PackedField::of(provider, base, (&type_name, field), span) {
        return Ok(packed.read(provider, instructions));
    }
    let aggregate_layout = provider
        .layouts
        .layout_for(&type_name)
        .ok_or_else(|| unsupported(span, "aggregate base has no neutral layout"))?;
    let metadata = provider
        .layouts
        .field_for(&type_name, field)
        .ok_or_else(|| without_place(provider, &type_name, field, span))?;
    let (ty, value_type) = slot_types(provider.layouts, &metadata.ty, metadata.indirect)
        .ok_or_else(|| unsupported(span, "aggregate field type has no neutral layout"))?;
    let mut result = provider.allocate_value(ty);
    instructions.push(BackendInstruction::AggregateFieldLoad {
        result,
        base,
        aggregate_layout,
        offset: metadata.offset,
        field_layout: metadata.layout,
        ty,
        span,
    });
    if metadata.indirect && matches!(ty, BackendValueType::Aggregate { .. }) {
        result = read_view_header(provider, result, metadata.layout, span, instructions);
    } else {
        provider.remember_value(result, value_type);
    }
    if provider.layouts.layout_for(&metadata.ty).is_some() {
        provider.remember_nominal_type(result, metadata.ty);
    }
    // What a view observes is in no place of the value that the field is read from.
    let aggregate =
        matches!(value_type, BackendValueType::Aggregate { .. } | BackendValueType::Enum { .. });
    if aggregate && !metadata.indirect {
        provider.remember_aggregate_place(result);
    }
    Ok(result)
}

/// The error for a view of the array field `field` of a pack whose elements are bits: no place of
/// the storage is such an array, and a copy would not be what the view observes.
/// REQ-CG-0076
fn without_place(
    provider: &SharedExpressionProvider<'_>,
    type_name: &TypeName,
    field: &str,
    span: SourceSpan,
) -> BackendContractError {
    let reason = match provider.layouts.is_pack(type_name) {
        true => format!(
            "the elements of `{field}` are bits of the pack `{}`, so a view of the array cannot be kept",
            type_name.name
        ),
        false => format!("aggregate field `{field}` has no neutral layout"),
    };
    unsupported(span, reason)
}

/// The value whose fields `object` names: a box gives its contents.
pub(super) fn lower_object(
    provider: &mut SharedExpressionProvider<'_>,
    object: &Expr,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let value = provider.lower_expression(object, instructions)?;
    super::super::boxed::contents_place(provider, value, span, instructions)
}

pub(super) fn lower_field_assignment(
    provider: &mut SharedExpressionProvider<'_>,
    object: &Expr,
    field: &str,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let base = lower_object(provider, object, span, instructions)?;
    let type_name = provider
        .nominal_type(base)
        .cloned()
        .ok_or_else(|| unsupported(span, "aggregate field assignment has no nominal type"))?;
    if let Some(packed) = PackedField::of(provider, base, (&type_name, field), span) {
        return packed.write(provider, value, instructions);
    }
    if let Some(array) = PackedArray::of(provider, base, field, span) {
        return array.copy_in(provider, value, instructions);
    }
    store_field_value(provider, base, &type_name, field, value, span, instructions)
}

/// Assigns the struct literal `value` to the whole owner `name`. The literal
/// is built in storage of its own first, so every field it reads, also a
/// field of the owner itself (`x = P { a: x.b, b: x.a, }`), is read before
/// anything is written (REQ-CG-0025, BUG-0245). The owner then takes that
/// storage, and the value it held is released as the analyzer planned
/// (ADR-0125). An owner whose value was moved or dropped holds nothing, so
/// the storage it had is never written (REQ-CG-0024, BUG-0235).
pub(super) fn assign_struct_literal(
    provider: &mut SharedExpressionProvider<'_>,
    name: &str,
    value: &Expr,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    if !matches!(value, Expr::StructLit { .. }) {
        return Err(unsupported(span, "aggregate assignment requires a struct literal"));
    }
    let literal = provider.lower_expression(value, instructions)?;
    provider.assign_owner(name, literal, span, instructions)
}

/// Stores the lowered `value` into the field `field` of `base`, a value of
/// `type_name`. The value the field held is released first when the
/// analyzer planned it for the assignment at `span` (ADR-0125): the new value
/// was evaluated already.
fn store_field_value(
    provider: &mut SharedExpressionProvider<'_>,
    base: BackendValueId,
    type_name: &TypeName,
    field: &str,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let metadata = provider.layouts.field_for(type_name, field).ok_or_else(|| {
        unsupported(span, format!("aggregate field `{field}` has no neutral layout"))
    })?;
    let (ty, value_type) = slot_types(provider.layouts, &metadata.ty, metadata.indirect)
        .ok_or_else(|| unsupported(span, "aggregate field type has no neutral layout"))?;
    let value = super::super::state::coerce_value_to_type(
        provider,
        value,
        Some(value_type),
        span,
        instructions,
    )?;
    if !metadata.indirect && provider.value_type(value) != Some(value_type) {
        return Err(unsupported(span, "aggregate field assignment type mismatch"));
    }
    let aggregate_layout = provider
        .layouts
        .layout_for(type_name)
        .ok_or_else(|| unsupported(span, "aggregate base has no neutral layout"))?;
    super::super::cleanup::emit_place_replacement(provider, span, base, instructions);
    instructions.push(BackendInstruction::AggregateFieldStore {
        base,
        aggregate_layout,
        offset: metadata.offset,
        field_layout: metadata.layout,
        value,
        ty,
        span,
    });
    if matches!(ty, BackendValueType::Aggregate { .. }) {
        super::super::cleanup::release_moved_storage(provider, value, span, instructions);
    }
    Ok(())
}

fn field_type_name(
    provider: &SharedExpressionProvider<'_>,
    base: BackendValueId,
    span: SourceSpan,
) -> Result<TypeName, BackendContractError> {
    provider
        .nominal_type(base)
        .cloned()
        .or_else(|| {
            provider.value_type(base).and_then(|value_type| match value_type {
                BackendValueType::Aggregate { layout } => provider.layouts.type_for_layout(layout),
                _ => None,
            })
        })
        .ok_or_else(|| {
            unsupported(
                span,
                format!(
                    "aggregate field access has no nominal type (value type: {:?})",
                    provider.value_type(base)
                ),
            )
        })
}
