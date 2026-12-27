use crate::ast::{Expr, StructFieldInit, TypeName};
use crate::codegen::{
    BackendAggregateField, BackendContractError, BackendExpressionProvider, BackendFieldLayout,
    BackendInstruction, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::super::SharedExpressionProvider;
use super::super::super::errors::{expression_span, unsupported};
use super::super::observed_blocks::own_observed_block;

pub(super) fn lower_struct_literal_expression(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Expr::StructLit { name, type_arguments, resolved_type, fields, span, .. } = expression
    else {
        return Err(unsupported(expression_span(expression), "struct literal expected"));
    };
    lower_struct_literal(
        provider,
        name,
        type_arguments,
        resolved_type.as_ref(),
        fields,
        *span,
        instructions,
    )
}

pub(super) fn lower_struct_literal(
    provider: &mut SharedExpressionProvider<'_>,
    name: &str,
    _type_arguments: &[TypeName],
    resolved_type: Option<&TypeName>,
    fields: &[StructFieldInit],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let type_name = resolved_type
        .cloned()
        .expect("internal compiler error: struct literal reached codegen without a resolved type");
    let layout = provider
        .layouts
        .layout_for(&type_name)
        .ok_or_else(|| unsupported(span, format!("aggregate `{name}` has no neutral layout")))?;
    let lowered_fields = lower_fields(provider, &type_name, fields, instructions)?;
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Aggregate { layout });
    provider.remember_nominal_type(result, type_name);
    // Only a field stored by value copies its source; a view field stores
    // an address.
    let moved = lowered_fields
        .iter()
        .filter(|field| matches!(field.ty, BackendValueType::Aggregate { .. }))
        .map(|field| field.value)
        .collect::<Vec<_>>();
    instructions.push(BackendInstruction::AggregateConstruct {
        result,
        layout,
        fields: lowered_fields,
        span,
    });
    for value in moved {
        super::super::cleanup::release_moved_storage(provider, value, span, instructions);
    }
    provider.remember_heap_owned_aggregate(result, layout);
    Ok(result)
}

fn lower_fields(
    provider: &mut SharedExpressionProvider<'_>,
    type_name: &TypeName,
    fields: &[StructFieldInit],
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Vec<BackendAggregateField>, BackendContractError> {
    fields.iter().map(|field| lower_field(provider, type_name, field, instructions)).collect()
}

fn lower_field(
    provider: &mut SharedExpressionProvider<'_>,
    type_name: &TypeName,
    field: &StructFieldInit,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendAggregateField, BackendContractError> {
    let slot = provider.layouts.field_for(type_name, &field.name).ok_or_else(|| {
        unsupported(field.span, format!("aggregate field `{}` has no neutral layout", field.name))
    })?;
    lower_slot(provider, &slot, &field.value, instructions)
}

/// The part that `value` is of the value whose field `slot` it is written for.
pub(in crate::codegen::shared_lowering::expression) fn lower_slot(
    provider: &mut SharedExpressionProvider<'_>,
    slot: &BackendFieldLayout,
    value: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendAggregateField, BackendContractError> {
    let span = expression_span(value);
    let (ty, value_type) =
        super::super::super::scalar_types::slot_types(provider.layouts, &slot.ty, slot.indirect)
            .ok_or_else(|| unsupported(span, "aggregate field type has no neutral layout"))?;
    let made = provider.lower_expression(value, instructions)?;
    if slot.indirect {
        own_observed_block(provider, value, made, span, instructions)?;
    }
    let value = super::super::state::coerce_value_to_type(
        provider,
        made,
        Some(value_type),
        span,
        instructions,
    )?;
    Ok(BackendAggregateField { offset: slot.offset, layout: slot.layout, value, ty })
}

/// Whether each part of `value`, a struct literal or a constructor, fills a slot that observes a
/// participant: an `abs` or `ins` field, or a payload slot declared as a view.
/// REQ-CG-0057: the arguments of a constructor are paired with its slots as everywhere
/// ([`crate::semantic::slots_stood_for`]).
/// REQ-CG-0038
pub(in crate::codegen::shared_lowering::expression) fn observed_parts(
    provider: &SharedExpressionProvider<'_>,
    value: &Expr,
) -> Vec<bool> {
    match value {
        Expr::StructLit { resolved_type: Some(literal), fields, .. } => fields
            .iter()
            .map(|field| provider.layouts.field_for(literal, &field.name))
            .map(|slot| slot.is_some_and(|slot| slot.indirect))
            .collect(),
        Expr::Constructor { enum_type: Some(enum_type), variant, arguments, .. } => {
            let slots = provider.enum_variant_payload_fields(enum_type, variant);
            let slots = slots.unwrap_or_default();
            let holding = slots.iter().map(|slot| (slot.name.as_str(), !slot.ty.holds_nothing()));
            let names = crate::semantic::argument_names(arguments);
            crate::semantic::slots_stood_for(names, &holding.collect::<Vec<_>>())
                .into_iter()
                .map(|place| place.is_some_and(|place| slots[place].ty.reference_role.is_some()))
                .collect()
        }
        _ => vec![false; value.evaluated_parts().len()],
    }
}
