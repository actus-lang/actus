use std::collections::BTreeMap;

use crate::ast::VerbDecl;

use super::super::super::{
    BackendContractError, BackendInstruction, BackendValueId, BackendValueType,
};
use super::super::errors::unsupported;
use super::super::scalar_types::{
    backend_value_type, integer_value_fits, scalar_backend_type_name,
};
use super::SharedExpressionProvider;

pub(super) fn set_binding_value(
    provider: &mut SharedExpressionProvider<'_>,
    name: &str,
    value: super::super::super::BackendValueId,
) {
    if let Some(scope_index) = provider
        .locals
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, scope)| scope.contains_key(name).then_some(index))
    {
        provider.locals[scope_index].insert(name.to_owned(), value);
    } else if provider.parameters.contains_key(name) {
        provider.parameters.insert(name.to_owned(), value);
    }
}

pub(super) fn snapshot_bindings(
    provider: &SharedExpressionProvider<'_>,
) -> BTreeMap<String, BackendValueId> {
    let mut bindings: BTreeMap<String, BackendValueId> =
        provider.parameters.iter().map(|(name, value)| (name.clone(), *value)).collect();
    for scope in &provider.locals {
        bindings.extend(scope.iter().map(|(name, value)| (name.clone(), *value)));
    }
    bindings
}

pub(super) fn parameter_types(
    verb: &VerbDecl,
    layouts: &impl super::super::super::BackendLayoutProvider,
) -> BTreeMap<BackendValueId, BackendValueType> {
    verb.params
        .iter()
        .enumerate()
        .filter_map(|(index, parameter)| {
            super::super::super::signature::lower_parameter(parameter, layouts)
                .ok()
                .map(|parameter| (BackendValueId(index as u32), parameter.ty))
        })
        .collect()
}

pub(super) fn enum_payload_types(
    verb: &VerbDecl,
    layouts: &impl super::super::super::BackendLayoutProvider,
) -> BTreeMap<(BackendValueId, u32), BackendValueType> {
    verb.params
        .iter()
        .enumerate()
        .filter(|(_, parameter)| {
            (parameter.ty.name == "Result" && parameter.ty.arguments.len() == 2)
                || (parameter.ty.name == "Option" && parameter.ty.arguments.len() == 1)
        })
        .flat_map(|(parameter_index, parameter)| {
            parameter.ty.arguments.iter().enumerate().filter_map(move |(index, payload)| {
                let discriminant = if parameter.ty.name == "Option" { 1 } else { index };
                backend_value_type(layouts, payload).map(|payload_type| {
                    ((BackendValueId(parameter_index as u32), discriminant as u32), payload_type)
                })
            })
        })
        .collect()
}

pub(super) fn copy_value_metadata(
    provider: &mut SharedExpressionProvider<'_>,
    source: BackendValueId,
    target: BackendValueId,
) {
    if let Some(type_name) = provider.nominal_type(source).cloned() {
        provider.remember_nominal_type(target, type_name);
    }
    let payloads = provider
        .enum_payload_types
        .iter()
        .filter_map(|((value, discriminant), ty)| {
            (*value == source).then_some((*discriminant, *ty))
        })
        .collect::<Vec<_>>();
    for (discriminant, ty) in payloads {
        provider.remember_enum_payload(target, discriminant, ty);
    }
}

pub(super) fn coerce_owner_value(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    declared_type: Option<&str>,
    span: crate::lexer::SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Some(declared_type) = declared_type else { return Ok(value) };
    let Some(target_type) = scalar_backend_type_name(declared_type) else { return Ok(value) };
    let source_type = provider
        .value_type(value)
        .ok_or_else(|| unsupported(span, "owner initializer type is unavailable"))?;
    if source_type == target_type {
        return Ok(value);
    }
    if matches!(source_type, BackendValueType::Float { .. })
        && matches!(target_type, BackendValueType::Float { .. })
    {
        return coerce_float_literal(provider, value, source_type, target_type, span, instructions);
    }
    if let Some(converted) =
        coerce_integer_literal(provider, value, source_type, target_type, instructions)
    {
        return Ok(converted);
    }
    let converted = provider.allocate();
    provider.remember_value(converted, target_type);
    instructions.push(BackendInstruction::IntegerCast {
        result: converted,
        source: value,
        source_type,
        target_type,
        span,
    });
    Ok(converted)
}

fn coerce_float_literal(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    source_type: BackendValueType,
    target_type: BackendValueType,
    span: crate::lexer::SourceSpan,
    instructions: &mut [BackendInstruction],
) -> Result<BackendValueId, BackendContractError> {
    if let Some(BackendInstruction::FloatConstant { ty, bits, .. }) = instructions
        .iter_mut()
        .rev()
        .find(|instruction| matches!(instruction, BackendInstruction::FloatConstant { result, .. } if *result == value))
    {
        if let BackendValueType::Float { width: 32 } = target_type {
            *ty = target_type;
            *bits = u64::from((f64::from_bits(*bits) as f32).to_bits());
            provider.remember_value(value, target_type);
            return Ok(value);
        }
        if let BackendValueType::Float { width: 64 } = target_type {
            *ty = target_type;
            *bits = f64::from_bits(*bits).to_bits();
            provider.remember_value(value, target_type);
            return Ok(value);
        }
    }
    Err(unsupported(
        span,
        format!(
            "non-literal floating-point width conversion from {:?} to {:?} is not supported by the shared contract",
            source_type, target_type
        ),
    ))
}

fn coerce_integer_literal(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    source_type: BackendValueType,
    target_type: BackendValueType,
    instructions: &mut [BackendInstruction],
) -> Option<BackendValueId> {
    let (
        BackendValueType::Integer { .. },
        BackendValueType::Integer { signed: target_signed, width: target_width },
    ) = (source_type, target_type)
    else {
        return None;
    };
    let Some(BackendInstruction::Constant { ty, value: literal, .. }) = instructions
        .iter_mut()
        .rev()
        .find(|instruction| matches!(instruction, BackendInstruction::Constant { result, .. } if *result == value))
    else {
        return None;
    };
    let fits = if target_signed {
        // A negated literal (`-N`) is stored as its 64-bit two's complement.
        let literal = *literal as i64;
        let minimum = if target_width == 64 { i64::MIN } else { -(1i64 << (target_width - 1)) };
        let maximum = if target_width == 64 { i64::MAX } else { (1i64 << (target_width - 1)) - 1 };
        (minimum..=maximum).contains(&literal)
    } else {
        // Semantic analysis already rejected negative literals for unsigned
        // targets, so an unsigned target accepts every value of its width.
        integer_value_fits(*literal, false, target_width)
    };
    if !fits {
        return None;
    }
    *ty = target_type;
    provider.remember_value(value, target_type);
    Some(value)
}

/// `value` at the integer type `target_type`: an unsuffixed literal that fits is written at that
/// type, any other integer is cast to it, and a value of another kind is left as it is.
/// REQ-TYPE-0029, BUG-0222: a literal is not cut to the default width before it is widened.
pub(super) fn coerce_value_to_type(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    target_type: Option<BackendValueType>,
    span: crate::lexer::SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Some(target_type) = target_type else { return Ok(value) };
    let source_type = provider
        .value_type(value)
        .ok_or_else(|| unsupported(span, "return value type is unavailable"))?;
    if source_type == target_type {
        return Ok(value);
    }
    if !matches!(source_type, BackendValueType::Integer { .. })
        || !matches!(target_type, BackendValueType::Integer { .. })
    {
        return Ok(value);
    }
    if let Some(retyped) =
        coerce_integer_literal(provider, value, source_type, target_type, instructions)
    {
        return Ok(retyped);
    }
    let converted = provider.allocate();
    provider.remember_value(converted, target_type);
    instructions.push(BackendInstruction::IntegerCast {
        result: converted,
        source: value,
        source_type,
        target_type,
        span,
    });
    Ok(converted)
}

/// Gives an unsuffixed integer literal the integer type its context requires
/// (the other operand, or the binding it is assigned to). A value that is not
/// a literal, or a literal that does not fit, keeps its type.
pub(super) fn retype_integer_literal(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    target_type: BackendValueType,
    instructions: &mut [BackendInstruction],
) -> BackendValueId {
    let Some(source_type) = provider.value_type(value) else { return value };
    if source_type == target_type {
        return value;
    }
    coerce_integer_literal(provider, value, source_type, target_type, instructions).unwrap_or(value)
}

/// Retypes whichever operand of an integer operation is a literal to the type
/// of the other operand, so both operands of one operation share one type.
pub(super) fn unify_literal_operands(
    provider: &mut SharedExpressionProvider<'_>,
    left: BackendValueId,
    right: BackendValueId,
    instructions: &mut Vec<BackendInstruction>,
) -> (BackendValueId, BackendValueId) {
    let (Some(left_type), Some(right_type)) =
        (provider.value_type(left), provider.value_type(right))
    else {
        return (left, right);
    };
    if left_type == right_type
        || !matches!(left_type, BackendValueType::Integer { .. })
        || !matches!(right_type, BackendValueType::Integer { .. })
    {
        return (left, right);
    }
    let right = retype_integer_literal(provider, right, left_type, instructions);
    if provider.value_type(right) == Some(left_type) {
        return (left, right);
    }
    let left = retype_integer_literal(provider, left, right_type, instructions);
    if provider.value_type(left) == Some(right_type) {
        return (left, right);
    }
    // A value that only literals typed, such as the merge of a conditional
    // value, takes the type of the other operand.
    for (value, target) in [(right, left_type), (left, right_type)] {
        if provider.literal_typed.contains(&value) {
            let converted = cast_literal_typed(provider, value, target, instructions);
            return if value == right { (left, converted) } else { (converted, right) };
        }
    }
    (left, right)
}

fn cast_literal_typed(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    target_type: BackendValueType,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let Some(source_type) = provider.value_type(value) else { return value };
    let result = provider.allocate();
    provider.remember_value(result, target_type);
    instructions.push(BackendInstruction::IntegerCast {
        result,
        source: value,
        source_type,
        target_type,
        span: crate::lexer::SourceSpan::new(0, 0),
    });
    result
}

/// An unsuffixed literal assigned to an integer binding takes the binding's
/// type, so every value a join merges has one type.
pub(super) fn retype_assigned_literal(
    provider: &mut SharedExpressionProvider<'_>,
    name: &str,
    value: BackendValueId,
    instructions: &mut [BackendInstruction],
) -> BackendValueId {
    let target = provider.binding_value(name).and_then(|previous| provider.value_type(previous));
    match target {
        Some(target @ BackendValueType::Integer { .. }) => {
            retype_integer_literal(provider, value, target, instructions)
        }
        _ => value,
    }
}
