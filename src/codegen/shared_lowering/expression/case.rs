use crate::ast::{CaseMode, VariantPayload};
use crate::lexer::SourceSpan;

use super::super::super::abi::RESULT_ERR;
use super::super::super::{
    BackendCaseMode, BackendContractError, BackendExpressionProvider, BackendInstruction,
    BackendValueId, BackendValueType,
};
use super::super::constructors;
use super::super::errors::unsupported;
use super::SharedExpressionProvider;

pub(super) fn lower_enum_variant_condition_value(
    provider: &mut SharedExpressionProvider<'_>,
    subject: BackendValueId,
    variant: &str,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    constructors::lower_enum_variant_condition_value(provider, subject, variant, span, instructions)
}

/// REQ-CG-0057: each sub-pattern of a pattern receives what the payload slot it stands for
/// holds ([`crate::semantic::slots_stood_for`]): one that names its slot stands for the slot
/// of that name, and the ones without a name for the slots that hold something, in the order
/// of those slots. A pattern has no sub-pattern for a slot of the type `Void`, which has no
/// bytes to read; the instance of a generic verb names the slot of each sub-pattern its verb
/// writes.
pub(super) fn bind_enum_variant_payload(
    provider: &mut SharedExpressionProvider<'_>,
    subject: BackendValueId,
    variant: &str,
    payload: Option<&VariantPayload>,
    mode: CaseMode,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let Some(payload) = payload else {
        return Err(unsupported(span, "enum case payload binding"));
    };
    constructors::variant_tag(provider, subject, variant, span)?;
    let layout = neutral_enum_layout(provider, subject, span)?;
    let fields = provider
        .nominal_type(subject)
        .and_then(|type_name| provider.enum_variant_payload_fields(type_name, variant))
        .ok_or_else(|| unsupported(span, "enum case payload fields"))?;
    let slots = fields.iter().map(|field| (field.name.as_str(), !field.ty.holds_nothing()));
    let written = crate::semantic::sub_patterns(payload);
    let names = written.iter().map(|item| item.name);
    let stood_for = crate::semantic::slots_stood_for(names, &slots.collect::<Vec<_>>());
    if stood_for.contains(&None) {
        return Err(unsupported(span, "enum case payload shape"));
    }
    for (item, field) in written.iter().zip(stood_for.into_iter().flatten()) {
        let (binding, field) = (item.binding.name.as_str(), &fields[field]);
        if binding == "_" {
            continue;
        }
        if field.ty.holds_nothing() {
            bind_nothing(provider, field, binding, span, instructions)?;
        } else {
            bind_enum_field(provider, subject, layout, field, binding, mode, span, instructions)?;
        }
    }
    Ok(())
}

/// REQ-CG-0057: binds `binding` for the payload slot `field` of the type `Void`, which the
/// instance of a generic verb keeps where its verb binds a value of a type parameter. The slot
/// has no bytes, so nothing of the enum value is read: the binding holds a value without bytes.
fn bind_nothing(
    provider: &mut SharedExpressionProvider<'_>,
    field: &super::super::super::BackendEnumPayloadField,
    binding: &str,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let layout = field.layout;
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Aggregate { layout });
    instructions.push(BackendInstruction::AggregateConstruct {
        result,
        layout,
        fields: Vec::new(),
        span,
    });
    provider.remember_nominal_type(result, field.ty.clone());
    provider.bind_owner(binding, result, None, span, instructions)
}

/// Binds `binding` to what the payload slot `field` of the enum value `subject` holds.
fn bind_enum_field(
    provider: &mut SharedExpressionProvider<'_>,
    subject: BackendValueId,
    layout: super::super::super::BackendEnumLayout,
    field: &super::super::super::BackendEnumPayloadField,
    binding: &str,
    mode: CaseMode,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let (payload_type, value_type) = provider
        .payload_slot_types(&field.ty)
        .ok_or_else(|| unsupported(span, "enum case payload source type"))?;
    let result = provider.allocate();
    provider.remember_value(result, value_type);
    instructions.push(BackendInstruction::EnumPayloadBinding {
        result,
        subject,
        layout,
        payload_type,
        payload_offset: field.offset,
        mode: match mode {
            CaseMode::Plain => BackendCaseMode::Plain,
            CaseMode::Abs => BackendCaseMode::Abs,
            CaseMode::Dat => BackendCaseMode::Dat,
        },
        span,
    });
    let value = match payload_type {
        BackendValueType::Aggregate { layout } if field.ty.reference_role.is_some() => {
            super::heap_blocks::read_view_header(provider, result, layout, span, instructions)
        }
        _ => result,
    };
    provider.remember_nominal_type(value, field.ty.clone());
    provider.bind_owner(binding, value, None, span, instructions)
}

/// BUG-0220: the `Err` value that a `?` returns from the verb, in the layout of
/// `return_type`, the verb's own `Result`. The `Result` that `source` holds may have another `Ok`
/// type, and so another size and another offset of the `Err` payload: its payload is then moved
/// out of `source` once and into a new `Err` of the verb's layout, which leaves `source` holding
/// nothing to release. A `source` of the verb's own layout is returned as it is.
pub(super) fn lower_try_error_value(
    provider: &mut SharedExpressionProvider<'_>,
    source: BackendValueId,
    return_type: Option<BackendValueType>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Some(BackendValueType::Enum { layout }) = return_type else { return Ok(source) };
    if provider.value_type(source) == return_type {
        return Ok(source);
    }
    let payload = try_error_payload(provider, source, span, instructions)?;
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Enum { layout });
    if let Some((_, payload_type)) = payload {
        provider.remember_enum_payload(result, RESULT_ERR, payload_type);
    }
    instructions.push(BackendInstruction::EnumConstruct {
        result,
        discriminant: RESULT_ERR,
        payload: payload.map(|(value, _)| value),
        layout,
        payload_type: payload.map(|(_, payload_type)| payload_type),
        span,
    });
    Ok(result)
}

/// Moves the `Err` payload out of the `Result` that `source` holds, with its type; `None` for an
/// `Err` that carries no value (`Void`).
fn try_error_payload(
    provider: &mut SharedExpressionProvider<'_>,
    source: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Option<(BackendValueId, BackendValueType)>, BackendContractError> {
    let layout = neutral_enum_layout(provider, source, span)?;
    let fields = provider
        .nominal_type(source)
        .and_then(|type_name| provider.enum_variant_payload_fields(type_name, "Err"))
        .ok_or_else(|| unsupported(span, "try Err payload fields"))?;
    let field = match fields.as_slice() {
        [] => return Ok(None),
        [field] if field.ty.holds_nothing() => return Ok(None),
        [field] => field,
        _ => return Err(unsupported(span, "try Err payload shape")),
    };
    let (payload_type, value_type) = provider
        .payload_slot_types(&field.ty)
        .ok_or_else(|| unsupported(span, "try Err payload type"))?;
    let payload = provider.allocate();
    provider.remember_value(payload, value_type);
    provider.remember_nominal_type(payload, field.ty.clone());
    instructions.push(BackendInstruction::EnumPayloadBinding {
        result: payload,
        subject: source,
        layout,
        payload_type,
        payload_offset: field.offset,
        mode: BackendCaseMode::Dat,
        span,
    });
    Ok(Some((payload, payload_type)))
}

fn neutral_enum_layout(
    provider: &SharedExpressionProvider<'_>,
    subject: BackendValueId,
    span: SourceSpan,
) -> Result<super::super::super::BackendEnumLayout, BackendContractError> {
    let layout = provider
        .value_type(subject)
        .and_then(|ty| match ty {
            BackendValueType::Enum { layout } => Some(layout),
            BackendValueType::NichePointerOption { layout, .. } => {
                Some(super::super::super::BackendEnumLayout {
                    layout,
                    discriminant_offset: 0,
                    discriminant_size: 4,
                    payload_offset: 0,
                    payload: None,
                    niche_pointer: true,
                })
            }
            _ => None,
        })
        .or_else(|| {
            provider.nominal_type(subject).and_then(|type_name| provider.enum_layout(type_name))
        });
    layout.ok_or_else(|| {
        unsupported(
            span,
            format!(
                "enum case subject is not a neutral enum value (subject type: {:?})",
                provider.value_type(subject)
            ),
        )
    })
}
