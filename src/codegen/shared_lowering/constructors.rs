use crate::ast::{Expr, TypeName};
use crate::lexer::SourceSpan;

use super::super::{
    BackendContractError, BackendEnumLayout, BackendExpressionProvider, BackendInstruction,
    BackendIntegerCompareOp, BackendValueId, BackendValueType,
};
use super::enum_payload::lower_named_enum_constructor;
use super::errors::{expression_span, unsupported};
use super::expression::SharedExpressionProvider;

/// REQ-TYPE-0015: lowers a constructor, the value of one variant of an enum
/// type, `Option`, `Result` and a variant without a payload included.
pub(super) fn lower_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Expr::Constructor { variant: method, arguments, enum_type, span } = expression else {
        return Err(unsupported(expression_span(expression), "constructor expected"));
    };
    let result_type = enum_type.clone();
    if result_type.name == "Option" && result_type.arguments.len() == 1 {
        let layout = provider
            .enum_layout(&result_type)
            .ok_or_else(|| unsupported(*span, "Option has no neutral layout"))?;
        return if layout.niche_pointer {
            lower_niche_option_constructor(
                provider,
                &result_type,
                method,
                arguments,
                *span,
                instructions,
            )
        } else {
            lower_regular_option_constructor(
                provider,
                &result_type,
                layout,
                method,
                arguments,
                *span,
                instructions,
            )
        };
    }
    if result_type.name != "Result" || result_type.arguments.len() != 2 {
        return lower_named_unit_enum(
            provider,
            &result_type,
            method,
            arguments,
            *span,
            instructions,
        );
    }
    lower_result_constructor(provider, &result_type, method, arguments, *span, instructions)
}

fn lower_regular_option_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    option_type: &TypeName,
    layout: BackendEnumLayout,
    method: &str,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let (discriminant, payload) = match method {
        "None" if arguments.is_empty() => (1, None),
        "Some" if arguments.len() == 1 => {
            let payload = provider.lower_expression(&arguments[0].expression, instructions)?;
            let declared = option_type.arguments.first();
            (0, Some(coerce_payload(provider, payload, declared, span, instructions)?))
        }
        _ => return Err(unsupported(span, "invalid Option constructor")),
    };
    let result = provider.allocate();
    let result_type = BackendValueType::Enum { layout };
    provider.remember_value(result, result_type);
    provider.remember_nominal_type(result, option_type.clone());
    let payload_type = payload
        .map(|value| {
            provider
                .value_type(value)
                .ok_or_else(|| unsupported(span, "Option payload type is unavailable"))
        })
        .transpose()?;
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

fn lower_niche_option_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    option_type: &TypeName,
    method: &str,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let layout = provider
        .enum_layout(option_type)
        .filter(|layout| layout.niche_pointer)
        .ok_or_else(|| unsupported(span, "Option payload is not a pointer reference"))?;
    let (discriminant, payload) = match method {
        "None" if arguments.is_empty() => (0, None),
        "Some" if arguments.len() == 1 => {
            let payload = provider.lower_expression(&arguments[0].expression, instructions)?;
            (1, Some(payload))
        }
        _ => return Err(unsupported(span, "invalid pointer Option constructor")),
    };
    let result = provider.allocate();
    provider.remember_value(
        result,
        BackendValueType::NichePointerOption { layout: layout.layout, payload_layout: None },
    );
    provider.remember_nominal_type(result, option_type.clone());
    if let Some(payload) = payload {
        let payload_type = provider
            .value_type(payload)
            .ok_or_else(|| unsupported(span, "Option payload type is unavailable"))?;
        provider.remember_enum_payload(result, 1, payload_type);
        instructions.push(BackendInstruction::EnumConstruct {
            result,
            discriminant,
            payload: Some(payload),
            layout,
            payload_type: Some(payload_type),
            span,
        });
    } else {
        instructions.push(BackendInstruction::EnumConstruct {
            result,
            discriminant,
            payload: None,
            layout,
            payload_type: None,
            span,
        });
    }
    Ok(result)
}

/// REQ-VIEW-0018: a `Result` payload declared as an `abs` view is stored as
/// the address of the viewed value, not copied.
fn lower_result_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    result_type: &TypeName,
    method: &str,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let discriminant = match method {
        "Ok" => 0,
        "Err" => 1,
        _ => return Err(unsupported(span, "unknown Result constructor")),
    };
    let [argument] = arguments else {
        return Err(unsupported(span, "Result constructors require exactly one payload"));
    };
    let unit_payload = matches!(
        &argument.expression,
        Expr::Call { callee, .. }
            if provider.call_returns_unit(callee)
    );
    if unit_payload {
        super::expression::lower_unit_call(provider, &argument.expression, instructions)?;
        return construct_result_unit(provider, result_type, discriminant, span, instructions);
    }
    let payload = provider.lower_expression(&argument.expression, instructions)?;
    let declared = result_type.arguments.get(discriminant as usize);
    let payload = coerce_payload(provider, payload, declared, span, instructions)?;
    let declared_view = declared.is_some_and(|declared| declared.reference_role.is_some());
    let payload_type = if declared_view {
        BackendValueType::Pointer
    } else {
        provider
            .value_type(payload)
            .ok_or_else(|| unsupported(span, "Result payload type is unavailable"))?
    };
    lower_result_constructor_payload(
        provider,
        result_type,
        method,
        payload,
        payload_type,
        span,
        instructions,
    )
}

/// The payload `value` at the declared payload type `declared` of its variant: an integer is
/// widened or narrowed to it, and an unsuffixed integer literal that fits is written at that type
/// (ADR-0052), so the whole payload slot holds the value. Any other payload is left as it is.
/// REQ-TYPE-0029, BUG-0222: a literal payload takes the declared width of the payload.
pub(super) fn coerce_payload(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    declared: Option<&TypeName>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let target = declared.and_then(|declared| provider.backend_value_type(declared));
    provider.coerce_value_to_type(value, target, span, instructions)
}

pub(super) fn lower_result_constructor_payload(
    provider: &mut SharedExpressionProvider<'_>,
    result_type: &TypeName,
    method: &str,
    payload: BackendValueId,
    payload_type: BackendValueType,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let discriminant = match method {
        "Ok" => 0,
        "Err" => 1,
        _ => return Err(unsupported(span, "unknown Result constructor")),
    };
    let layout = provider
        .enum_layout(result_type)
        .ok_or_else(|| unsupported(span, "Result payload layout is unavailable"))?;
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Enum { layout });
    provider.remember_nominal_type(result, result_type.clone());
    provider.remember_enum_payload(result, discriminant, payload_type);
    instructions.push(BackendInstruction::EnumConstruct {
        result,
        discriminant,
        payload: Some(payload),
        layout,
        payload_type: Some(payload_type),
        span,
    });
    provider.release_stored_payload(Some(payload), Some(payload_type), span, instructions);
    Ok(result)
}

fn construct_result_unit(
    provider: &mut SharedExpressionProvider<'_>,
    result_type: &TypeName,
    discriminant: u32,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let layout = provider
        .enum_layout(result_type)
        .ok_or_else(|| unsupported(span, "Result unit payload has no neutral layout"))?;
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Enum { layout });
    provider.remember_nominal_type(result, result_type.clone());
    instructions.push(BackendInstruction::EnumConstruct {
        result,
        discriminant,
        payload: None,
        layout,
        payload_type: None,
        span,
    });
    Ok(result)
}

pub(super) fn lower_named_unit_enum(
    provider: &mut SharedExpressionProvider<'_>,
    type_name: &TypeName,
    variant: &str,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Some((discriminant, is_unit)) = provider.enum_variant(type_name, variant) else {
        return Err(unsupported(span, "unknown named enum variant"));
    };
    let layout = provider
        .enum_layout(type_name)
        .ok_or_else(|| unsupported(span, "named enum has no neutral layout"))?;
    if layout.niche_pointer {
        return lower_niche_option_constructor(
            provider,
            type_name,
            variant,
            arguments,
            span,
            instructions,
        );
    }
    lower_named_enum_constructor(
        provider,
        type_name,
        variant,
        discriminant,
        is_unit,
        layout,
        arguments,
        span,
        instructions,
    )
}

pub(super) fn lower_enum_variant_condition_value(
    provider: &mut SharedExpressionProvider<'_>,
    subject_value: BackendValueId,
    variant: &str,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let subject_type = provider
        .value_type(subject_value)
        .ok_or_else(|| unsupported(span, "enum case subject is not a neutral enum value"))?;
    let layout = enum_subject_layout(provider, subject_value, subject_type, span)?;
    let discriminant =
        enum_case_discriminant(provider, subject_value, layout, subject_type, variant, span)?;
    let integer = BackendValueType::Integer { signed: false, width: 32 };
    let actual = if matches!(subject_type, BackendValueType::Integer { .. }) {
        subject_value
    } else {
        let actual = provider.allocate();
        provider.remember_value(actual, integer);
        instructions.push(BackendInstruction::EnumDiscriminant {
            result: actual,
            subject: subject_value,
            layout,
            span,
        });
        actual
    };
    let expected = provider.allocate();
    provider.remember_value(expected, integer);
    instructions.push(BackendInstruction::Constant {
        result: expected,
        ty: integer,
        value: u64::from(discriminant),
        span,
    });
    let condition = provider.allocate();
    provider.remember_value(condition, BackendValueType::Bool);
    instructions.push(BackendInstruction::IntegerCompare {
        result: condition,
        operation: BackendIntegerCompareOp::Equals,
        left: actual,
        right: expected,
        signed: false,
        span,
    });
    Ok(condition)
}

/// Resolves the layout of a `case` subject. An integer subject is a unit enum,
/// and a pointer subject is the address of an enum held behind an `abs` or
/// `ins` field; both resolve through the subject's nominal enum type. Any
/// other subject must itself be a neutral enum value.
fn enum_subject_layout(
    provider: &SharedExpressionProvider<'_>,
    subject_value: BackendValueId,
    subject_type: BackendValueType,
    span: SourceSpan,
) -> Result<BackendEnumLayout, BackendContractError> {
    let nominal_layout = || {
        provider.nominal_type(subject_value).and_then(|type_name| provider.enum_layout(type_name))
    };
    match subject_type {
        BackendValueType::Integer { .. } => nominal_layout()
            .ok_or_else(|| unsupported(span, "unit enum case has no neutral layout")),
        BackendValueType::Pointer => match nominal_layout() {
            Some(layout) => Ok(layout),
            None => enum_case_layout(subject_type, span),
        },
        _ => enum_case_layout(subject_type, span),
    }
}

pub(super) fn enum_case_layout(
    subject_type: BackendValueType,
    span: SourceSpan,
) -> Result<BackendEnumLayout, BackendContractError> {
    match subject_type {
        BackendValueType::Enum { layout } => Ok(layout),
        BackendValueType::NichePointerOption { layout, .. } => Ok(BackendEnumLayout {
            layout,
            discriminant_offset: 0,
            discriminant_size: 4,
            payload_offset: 0,
            payload: None,
            niche_pointer: true,
        }),
        _ => Err(unsupported(span, "enum case subject is not a neutral enum value")),
    }
}

fn enum_case_discriminant(
    provider: &SharedExpressionProvider<'_>,
    subject: BackendValueId,
    layout: BackendEnumLayout,
    subject_type: BackendValueType,
    variant: &str,
    span: SourceSpan,
) -> Result<u32, BackendContractError> {
    let niche_option = matches!(subject_type, BackendValueType::NichePointerOption { .. });
    match variant {
        "Ok" => Ok(0),
        "Err" => Ok(1),
        "Some" if niche_option => Ok(1),
        "None" if niche_option => Ok(0),
        "Some" => Ok(0),
        "None" => Ok(1),
        _ => provider
            .nominal_type(subject)
            .and_then(|type_name| provider.enum_variant(type_name, variant))
            .or_else(|| provider.enum_variant_for_layout(layout, variant))
            .map(|(id, _)| id)
            .ok_or_else(|| unsupported(span, "unknown enum case variant")),
    }
}
