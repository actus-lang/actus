use crate::ast::{Expr, TypeName};
use crate::codegen::body::BackendExpressionProvider;
use crate::codegen::contract::LiteralNumber;
use crate::lexer::SourceSpan;

use super::super::super::{
    BackendContractError, BackendInstruction, BackendIntegerBinaryOp, BackendValueId,
    BackendValueType, SymbolIdentity,
};
use super::super::errors::unsupported;
use super::SharedExpressionProvider;

/// The type of the integer literal `number`. A literal without a suffix is an `Int` until the
/// place that receives it gives it a type; one that 64 bits do not hold with their sign has the
/// smallest type that holds it, so that its number is never cut.
pub(super) fn integer_literal_type(
    suffix: Option<&str>,
    number: LiteralNumber,
) -> BackendValueType {
    let int = BackendValueType::Integer { signed: true, width: 32 };
    let Some(suffix) = suffix else {
        let wider = [(false, 64), (true, 128), (false, 128)]
            .map(|(signed, width)| BackendValueType::Integer { signed, width });
        let held = std::iter::once(int).filter(|int| number.constant_value(*int).is_some());
        let wider = wider.into_iter().filter(|ty| ty.holds_number(number));
        return held.chain(wider).next().unwrap_or(int);
    };
    // Any `i1`..`i128` / `u1`..`u128` suffix keeps its own width; the literal is a
    // two's-complement bit pattern of that width.
    let (signed, width) = match suffix {
        "usize" => (false, 64),
        "isize" => (true, 64),
        _ => match crate::ast::primitive_type(suffix) {
            Some(crate::ast::PrimitiveType::Integer { signed, width }) => (signed, width),
            _ => (true, 32),
        },
    };
    BackendValueType::Integer { signed, width }
}

/// The number `number` of the type `ty`. One that 64 bits do not hold is put together from its two
/// halves.
/// REQ-CG-0074
pub(super) fn integer_constant(
    provider: &mut SharedExpressionProvider<'_>,
    ty: BackendValueType,
    number: LiteralNumber,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let mut constant = |provider: &mut SharedExpressionProvider<'_>, ty, value| {
        let result = provider.allocate_value(ty);
        instructions.push(BackendInstruction::Constant { result, ty, value, span });
        result
    };
    if let Some(value) = number.constant_value(ty) {
        return constant(provider, ty, value);
    }
    let word = BackendValueType::Integer { signed: false, width: 64 };
    let high = constant(provider, ty, (number.bits() >> 64) as u64);
    let count = constant(provider, word, 64);
    let low = constant(provider, word, number.bits() as u64);
    let [raised, extended, result] = [(); 3].map(|()| provider.allocate_value(ty));
    let binary = |operation, result, left, right| BackendInstruction::IntegerBinary {
        result,
        operation,
        left,
        right,
        ty,
        span,
    };
    instructions.extend([
        binary(BackendIntegerBinaryOp::ShiftLeft, raised, high, count),
        BackendInstruction::IntegerCast {
            result: extended,
            source: low,
            source_type: word,
            target_type: ty,
            span,
        },
        binary(BackendIntegerBinaryOp::BitwiseOr, result, raised, extended),
    ]);
    provider.literal_typed.insert(result);
    result
}

pub(super) fn lower_float_literal(
    provider: &mut SharedExpressionProvider<'_>,
    value: &str,
    suffix: Option<&str>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let ty = match suffix {
        Some("f32") => BackendValueType::Float { width: 32 },
        Some("f64") | None => BackendValueType::Float { width: 64 },
        Some(other) => return Err(unsupported(span, format!("invalid float suffix `{other}`"))),
    };
    let bits = match ty {
        BackendValueType::Float { width: 32 } => value
            .parse::<f32>()
            .map(|value| u64::from(value.to_bits()))
            .map_err(|_| unsupported(span, format!("invalid f32 literal `{value}`")))?,
        BackendValueType::Float { width: 64 } => value
            .parse::<f64>()
            .map(f64::to_bits)
            .map_err(|_| unsupported(span, format!("invalid f64 literal `{value}`")))?,
        _ => unreachable!(),
    };
    let result = provider.allocate();
    provider.remember_value(result, ty);
    instructions.push(BackendInstruction::FloatConstant { result, ty, bits, span });
    Ok(result)
}

pub(super) fn lower_buffer_literal(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let length = provider.lower_expression(expression, instructions)?;
    let length_type = provider
        .value_type(length)
        .ok_or_else(|| unsupported(span, "Buffer length type is unavailable"))?;
    let length = if length_type == (BackendValueType::Integer { signed: false, width: 64 }) {
        length
    } else {
        let converted = provider.allocate();
        let target = BackendValueType::Integer { signed: false, width: 64 };
        instructions.push(BackendInstruction::IntegerCast {
            result: converted,
            source: length,
            source_type: length_type,
            target_type: target,
            span,
        });
        provider.remember_value(converted, target);
        converted
    };
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Pointer);
    provider.remember_nominal_type(result, TypeName::builtin("Buffer", Vec::new(), None, span));
    instructions.push(BackendInstruction::Call {
        callee: SymbolIdentity::external_raw(crate::runtime::BUFFER_ALLOCATE_SYMBOL)
            .map_err(|error| unsupported(span, error.to_string()))?,
        arguments: vec![length],
        result: Some(result),
        span,
    });
    Ok(result)
}
