use crate::ast::TypeName;
use crate::lexer::SourceSpan;

use super::super::{
    BackendAggregateField, BackendContractError, BackendEnumLayout, BackendExpressionProvider,
    BackendInstruction, BackendValueId, BackendValueType,
};
use super::constructors::{lower_only_slot, lower_payload};
use super::errors::unsupported;
use super::expression::SharedExpressionProvider;

pub(super) fn lower_named_enum_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    type_name: &TypeName,
    variant: &str,
    discriminant: u32,
    is_unit: bool,
    layout: BackendEnumLayout,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let payload = lower_named_enum_payload(
        provider,
        type_name,
        variant,
        is_unit,
        layout,
        arguments,
        span,
        instructions,
    )?;
    let payload_type = payload
        .map(|value| stored_payload_type(provider, type_name, variant, value, span))
        .transpose()?;
    if layout.payload.is_none() {
        return Ok(construct_tag_alone(provider, type_name, discriminant, span, instructions));
    }
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Enum { layout });
    provider.remember_nominal_type(result, type_name.clone());
    if let Some(payload_type) = payload_type {
        provider.remember_enum_payload(result, discriminant, payload_type);
    }
    instructions.push(BackendInstruction::EnumConstruct {
        result,
        discriminant,
        payload,
        layout,
        payload_type,
        span,
    });
    provider.release_stored_payload(payload, payload_type, span, instructions);
    Ok(result)
}

/// The value of a variant of an enum type none of whose variants stores a payload: such a type
/// is its tag, one word, in every place that holds it (a result, a field, a parameter, a local).
/// REQ-CG-0056: the built-in `Result` whose two payloads have the type `Void` is such a type, as
/// an enum of a program whose slots all have the type `Void` is.
pub(super) fn construct_tag_alone(
    provider: &mut SharedExpressionProvider<'_>,
    type_name: &TypeName,
    discriminant: u32,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let result = construct_tag(provider, discriminant, span, instructions);
    provider.remember_nominal_type(result, type_name.clone());
    result
}

/// The tag `discriminant` that is the whole value of an enum type that stores no payload.
pub(super) fn construct_tag(
    provider: &mut SharedExpressionProvider<'_>,
    discriminant: u32,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let result = provider.allocate();
    let value_type = BackendValueType::Integer { signed: false, width: 32 };
    provider.remember_value(result, value_type);
    instructions.push(BackendInstruction::Constant {
        result,
        ty: value_type,
        value: u64::from(discriminant),
        span,
    });
    result
}

/// REQ-VIEW-0018: the payload type of a variant whose single payload is an
/// `abs` view is the one that stores a view, whatever the lowered expression
/// is (a viewed struct lowers to its own address, which must be stored as
/// that address and not copied into the payload).
fn view_payload_type(
    provider: &SharedExpressionProvider<'_>,
    type_name: &TypeName,
    variant: &str,
) -> Option<BackendValueType> {
    let fields = provider.enum_variant_payload_fields(type_name, variant)?;
    match fields.as_slice() {
        [field] if field.ty.reference_role.is_some() => {
            provider.payload_slot_types(&field.ty).map(|(stored, _)| stored)
        }
        _ => None,
    }
}

/// REQ-VIEW-0018: the type under which the lowered payload `value` of
/// `variant` is stored: that of a view for an `abs` view payload, otherwise
/// the type of the value.
fn stored_payload_type(
    provider: &SharedExpressionProvider<'_>,
    type_name: &TypeName,
    variant: &str,
    value: BackendValueId,
    span: SourceSpan,
) -> Result<BackendValueType, BackendContractError> {
    view_payload_type(provider, type_name, variant)
        .or_else(|| provider.value_type(value))
        .ok_or_else(|| unsupported(span, "named enum payload type is unavailable"))
}

/// The payload of a constructor of `variant`, made from its arguments.
/// REQ-CG-0056, REQ-TYPE-0057: a payload slot of the type `Void` holds nothing, so it takes no
/// argument and has no bytes; a variant whose slots are all of that type has no payload.
/// REQ-CG-0057: each argument gives its value to the slot it stands for
/// ([`crate::semantic::slots_stood_for`]). An argument that the instance of a generic verb
/// keeps for a slot of the type `Void` is evaluated where it stands, and nothing of it is stored.
fn lower_named_enum_payload(
    provider: &mut SharedExpressionProvider<'_>,
    type_name: &TypeName,
    variant: &str,
    is_unit: bool,
    layout: BackendEnumLayout,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Option<BackendValueId>, BackendContractError> {
    if is_unit {
        if arguments.is_empty() {
            return Ok(None);
        }
        return Err(unsupported(span, "named enum unit variants cannot carry a payload"));
    }
    let Some(fields) = provider.enum_variant_payload_fields(type_name, variant) else {
        return Err(unsupported(span, "named enum payload fields are unavailable"));
    };
    if let [field] = fields.as_slice() {
        let slot = (field.name.as_str(), &field.ty);
        return lower_only_slot(provider, slot, arguments, span, instructions);
    }
    let slots = fields.iter().map(|field| (field.name.as_str(), !field.ty.holds_nothing()));
    let names = crate::semantic::argument_names(arguments);
    let stood_for = crate::semantic::slots_stood_for(names, &slots.collect::<Vec<_>>());
    let mut lowered_fields = Vec::new();
    // The values are made in the order in which the arguments are written.
    for (argument, slot) in arguments.iter().zip(stood_for) {
        let field = slot
            .and_then(|place| fields.get(place))
            .ok_or_else(|| unsupported(span, "named enum payload field is unavailable"))?;
        if field.ty.holds_nothing() {
            provider.lower_expression(&argument.expression, instructions)?;
        } else {
            let part = lower_payload_field(provider, field, argument, span, instructions)?;
            lowered_fields.push(part);
        }
    }
    if lowered_fields.is_empty() {
        return Ok(None);
    }
    let payload_layout = layout
        .payload
        .ok_or_else(|| unsupported(span, "named enum payload has no neutral layout"))?;
    Ok(Some(construct_named_payload(provider, payload_layout, lowered_fields, span, instructions)))
}

/// The value that `argument` gives the payload slot `field`, at the type of the slot.
fn lower_payload_field(
    provider: &mut SharedExpressionProvider<'_>,
    field: &crate::codegen::BackendEnumPayloadField,
    argument: &crate::ast::Argument,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendAggregateField, BackendContractError> {
    let declared = Some(&field.ty);
    let value = lower_payload(provider, &argument.expression, declared, instructions)?;
    let (ty, value_type) = provider
        .payload_slot_types(&field.ty)
        .ok_or_else(|| unsupported(span, "named enum payload field type is unavailable"))?;
    let value = provider.coerce_value_to_type(value, Some(value_type), span, instructions)?;
    Ok(BackendAggregateField { offset: field.offset, layout: field.layout, value, ty })
}

/// Builds the payload of a variant with named fields from `fields`, and
/// releases the heap block of each large field once its bytes are in the
/// payload, which moved them (REQ-CG-0029).
fn construct_named_payload(
    provider: &mut SharedExpressionProvider<'_>,
    payload_layout: crate::codegen::BackendLayout,
    fields: Vec<BackendAggregateField>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Aggregate { layout: payload_layout });
    let moved = fields.iter().map(|field| (Some(field.value), Some(field.ty))).collect::<Vec<_>>();
    instructions.push(BackendInstruction::AggregateConstruct {
        result,
        layout: payload_layout,
        fields,
        span,
    });
    for (value, ty) in moved {
        provider.release_stored_payload(value, ty, span, instructions);
    }
    provider.remember_heap_owned_aggregate(result, payload_layout);
    result
}
