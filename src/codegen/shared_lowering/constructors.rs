use crate::ast::{Expr, LanguageEnum, TypeName};
use crate::lexer::SourceSpan;

use super::super::abi::{OPTION_NONE, OPTION_SOME, RESULT_ERR, RESULT_OK};
use super::super::{
    BackendContractError, BackendEnumLayout, BackendExpressionProvider, BackendInstruction,
    BackendIntegerCompareOp, BackendValueId, BackendValueType,
};
use super::enum_payload::{construct_tag_alone, lower_named_enum_constructor};
use super::errors::{expression_span, unsupported};
use super::expression::SharedExpressionProvider;

/// REQ-TYPE-0015: lowers a constructor, the value of one variant of an enum
/// type, `Option`, `Result` and a variant without a payload included.
pub(super) fn lower_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Expr::Constructor {
        variant: method, arguments, enum_type: Some(result_type), span, ..
    } = expression
    else {
        return Err(unsupported(
            expression_span(expression),
            "constructor of a known type expected",
        ));
    };
    match result_type.language_enum() {
        Some(LanguageEnum::Option) => {
            lower_option_constructor(provider, result_type, method, arguments, *span, instructions)
        }
        Some(LanguageEnum::Result) => {
            lower_result_constructor(provider, result_type, method, arguments, *span, instructions)
        }
        None => {
            lower_named_unit_enum(provider, result_type, method, arguments, *span, instructions)
        }
    }
}

fn lower_option_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    option_type: &TypeName,
    method: &str,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let layout = provider
        .enum_layout(option_type)
        .ok_or_else(|| unsupported(span, "Option has no neutral layout"))?;
    if layout.niche_pointer {
        return lower_niche_option_constructor(
            provider,
            option_type,
            method,
            arguments,
            span,
            instructions,
        );
    }
    lower_regular_option_constructor(
        provider,
        option_type,
        layout,
        method,
        arguments,
        span,
        instructions,
    )
}

/// REQ-CG-0056, REQ-TYPE-0057: a `Some` whose payload has the type `Void` is written without
/// an argument and has no payload bytes.
fn lower_regular_option_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    option_type: &TypeName,
    layout: BackendEnumLayout,
    method: &str,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let (discriminant, payload) = match (method, option_type.arguments.as_slice()) {
        ("None", _) if arguments.is_empty() => (OPTION_NONE, None),
        // A `Some` of the type `Void` holds nothing: the tag alone says that it is one.
        ("Some", [held]) => {
            (OPTION_SOME, lower_only_slot(provider, ("0", held), arguments, span, instructions)?)
        }
        _ => return Err(unsupported(span, "invalid Option constructor")),
    };
    let result = provider.allocate();
    let result_type = BackendValueType::Enum { layout };
    provider.remember_value(result, result_type);
    provider.remember_nominal_type(result, option_type.clone());
    let declared = &option_type.arguments[0];
    let payload_type =
        payload.map(|value| payload_type(provider, declared, value, span)).transpose()?;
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
        "None" if arguments.is_empty() => (OPTION_NONE, None),
        "Some" if arguments.len() == 1 => {
            let declared = option_type.arguments.first();
            let value = &arguments[0].expression;
            (OPTION_SOME, Some(lower_payload(provider, value, declared, instructions)?))
        }
        _ => return Err(unsupported(span, "invalid pointer Option constructor")),
    };
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::NichePointerOption { layout: layout.layout });
    provider.remember_nominal_type(result, option_type.clone());
    if let Some(payload) = payload {
        let payload_type = provider
            .value_type(payload)
            .ok_or_else(|| unsupported(span, "Option payload type is unavailable"))?;
        provider.remember_enum_payload(result, discriminant, payload_type);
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
/// REQ-CG-0056, REQ-TYPE-0057: a payload of the type `Void` holds nothing, so its constructor
/// is written without an argument and stores the tag alone.
fn lower_result_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    result_type: &TypeName,
    method: &str,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let (discriminant, declared) = match (method, result_type.arguments.as_slice()) {
        ("Ok", [declared, _]) => (RESULT_OK, declared),
        ("Err", [_, declared]) => (RESULT_ERR, declared),
        _ => return Err(unsupported(span, "unknown Result constructor")),
    };
    let payload = lower_only_slot(provider, ("0", declared), arguments, span, instructions)?;
    let Some(payload) = payload else {
        return construct_result_unit(provider, result_type, discriminant, span, instructions);
    };
    let payload_type = payload_type(provider, declared, payload, span)?;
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

/// How the payload `value` of the declared type `declared` is stored: as a view, or as the value
/// that it is.
/// REQ-VIEW-0018
fn payload_type(
    provider: &SharedExpressionProvider<'_>,
    declared: &TypeName,
    value: BackendValueId,
    span: SourceSpan,
) -> Result<BackendValueType, BackendContractError> {
    let stored = match declared.reference_role {
        Some(_) => provider.payload_slot_types(declared).map(|(stored, _)| stored),
        None => provider.value_type(value),
    };
    stored.ok_or_else(|| unsupported(span, "the type of a payload is unavailable"))
}

/// The value that `arguments` of a constructor give the payload slot `slot` (its name and its
/// declared type), the only slot of the variant; `None` for a slot of the type `Void`.
/// REQ-CG-0056, REQ-TYPE-0057: a slot of the type `Void` holds nothing, so it stores nothing.
/// REQ-CG-0057: the arguments are paired with the slot as everywhere
/// ([`crate::semantic::slots_stood_for`]). An argument that the instance of a generic verb keeps
/// for a slot of the type `Void` is evaluated where it stands, and nothing of it is stored.
pub(super) fn lower_only_slot(
    provider: &mut SharedExpressionProvider<'_>,
    (name, declared): (&str, &TypeName),
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Option<BackendValueId>, BackendContractError> {
    let holds = !declared.holds_nothing();
    let names = crate::semantic::argument_names(arguments);
    let stood_for = crate::semantic::slots_stood_for(names, &[(name, holds)]);
    let mut payload = None;
    for (argument, slot) in arguments.iter().zip(stood_for) {
        if slot.is_none() || payload.is_some() {
            return Err(unsupported(span, "an argument of this constructor has no payload slot"));
        }
        let value = &argument.expression;
        if holds {
            payload = Some(lower_payload(provider, value, Some(declared), instructions)?);
        } else {
            provider.lower_expression(value, instructions)?;
        }
    }
    if holds && payload.is_none() {
        return Err(unsupported(span, "the payload slot of this constructor has no argument"));
    }
    Ok(payload)
}

/// The value of `expression` as a payload of the declared type `declared`: one that the payload
/// observes when the type is a view.
pub(super) fn lower_payload(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    declared: Option<&TypeName>,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let span = expression_span(expression);
    let value = provider.lower_expression(expression, instructions)?;
    if declared.is_some_and(|declared| declared.reference_role.is_some()) {
        super::expression::own_observed_block(provider, expression, value, span, instructions)?;
    }
    coerce_payload(provider, value, declared, span, instructions)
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
    let (discriminant, _) = provider
        .enum_variant(result_type, method)
        .ok_or_else(|| unsupported(span, "unknown Result constructor"))?;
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

/// The `Ok` or `Err` of a `Result` whose payload of that variant has the type `Void`.
/// REQ-CG-0056: when the other payload has the type `Void` too, the type stores no payload at
/// all and its value is the tag alone, in the same form as in every place that holds it.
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
    if layout.payload.is_none() {
        return Ok(construct_tag_alone(provider, result_type, discriminant, span, instructions));
    }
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
    let discriminant = variant_tag(provider, subject_value, variant, span)?;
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

/// REQ-CG-0033: the tag that says the enum value `subject` holds `variant`. The type of
/// the value decides: a variant of a program's enum may have the name of a variant of `Option`
/// or `Result`.
pub(super) fn variant_tag(
    provider: &SharedExpressionProvider<'_>,
    subject: BackendValueId,
    variant: &str,
    span: SourceSpan,
) -> Result<u32, BackendContractError> {
    provider
        .nominal_type(subject)
        .and_then(|type_name| provider.enum_variant(type_name, variant))
        .map(|(tag, _)| tag)
        .ok_or_else(|| unsupported(span, format!("no type says which variant `{variant}` is")))
}
