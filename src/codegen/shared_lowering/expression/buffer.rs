use crate::ast::Expr;
use crate::lexer::SourceSpan;

use super::super::super::{
    BackendContractError, BackendInstruction, BackendValueId, BackendValueType,
};
use super::super::errors::unsupported;
use super::SharedExpressionProvider;
use crate::codegen::BackendExpressionProvider;

/// The failure of a buffer access outside the buffer's length: an index, and a view made by
/// `raw_slice` (REQ-VIEW-0095), trap with the same message.
pub(super) const BUFFER_INDEX_OUTSIDE_LENGTH: &str = "Buffer index is outside the Buffer length";

pub(super) fn lower_buffer_element_from_base(
    provider: &mut SharedExpressionProvider<'_>,
    base: BackendValueId,
    index: &Expr,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let index = provider.lower_expression(index, instructions)?;
    let index_type = provider
        .value_type(index)
        .ok_or_else(|| unsupported(span, "Buffer index type is unavailable"))?;
    let index_i32 = if index_type == (BackendValueType::Integer { signed: true, width: 32 }) {
        index
    } else {
        let converted = provider.allocate();
        let target_type = BackendValueType::Integer { signed: true, width: 32 };
        provider.remember_value(converted, target_type);
        instructions.push(BackendInstruction::IntegerCast {
            result: converted,
            source: index,
            source_type: index_type,
            target_type,
            span,
        });
        converted
    };
    let raw = provider.allocate();
    let raw_type = BackendValueType::Integer { signed: true, width: 32 };
    provider.remember_value(raw, raw_type);
    instructions.push(BackendInstruction::Call {
        callee: crate::codegen::SymbolIdentity::external_raw(crate::runtime::BUFFER_BYTE_AT_SYMBOL)
            .map_err(|error| unsupported(span, error.to_string()))?,
        arguments: vec![base, index_i32],
        result: Some(raw),
        span,
    });
    instructions.push(BackendInstruction::TrapIfBufferIndexOutOfBounds {
        status: raw,
        reason: BUFFER_INDEX_OUTSIDE_LENGTH.to_owned(),
        span,
    });
    let result = provider.allocate();
    let result_type = BackendValueType::Integer { signed: false, width: 8 };
    provider.remember_value(result, result_type);
    instructions.push(BackendInstruction::IntegerCast {
        result,
        source: raw,
        source_type: raw_type,
        target_type: result_type,
        span,
    });
    Ok(result)
}

pub(super) fn lower_buffer_element_assignment_from_base(
    provider: &mut SharedExpressionProvider<'_>,
    base: BackendValueId,
    index: &Expr,
    value: &Expr,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let index = provider.lower_expression(index, instructions)?;
    let value = provider.lower_expression(value, instructions)?;
    lower_buffer_element_store(provider, base, index, value, span, instructions)
}

pub(super) fn lower_buffer_element_store(
    provider: &mut SharedExpressionProvider<'_>,
    base: BackendValueId,
    index: BackendValueId,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let index = checked_i32(provider, index, span, instructions)?;
    let value_type = provider
        .value_type(value)
        .ok_or_else(|| unsupported(span, "Buffer byte value type is unavailable"))?;
    let byte_type = BackendValueType::Integer { signed: false, width: 8 };
    let value = if value_type == byte_type {
        value
    } else if matches!(value_type, BackendValueType::Integer { width: 32, .. }) {
        let converted = provider.allocate();
        provider.remember_value(converted, byte_type);
        instructions.push(BackendInstruction::IntegerCast {
            result: converted,
            source: value,
            source_type: value_type,
            target_type: byte_type,
            span,
        });
        converted
    } else {
        return Err(unsupported(span, "Buffer byte assignment requires an 8-bit integer"));
    };
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Integer { signed: true, width: 32 });
    instructions.push(BackendInstruction::Call {
        callee: crate::codegen::SymbolIdentity::external_raw(
            crate::runtime::BUFFER_BYTE_SET_SYMBOL,
        )
        .map_err(|error| unsupported(span, error.to_string()))?,
        arguments: vec![base, index, value],
        result: Some(result),
        span,
    });
    instructions.push(BackendInstruction::TrapIfBufferIndexOutOfBounds {
        status: result,
        reason: BUFFER_INDEX_OUTSIDE_LENGTH.to_owned(),
        span,
    });
    Ok(())
}

pub(super) fn checked_i32(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let source_type = provider
        .value_type(value)
        .ok_or_else(|| unsupported(span, "Buffer index type is unavailable"))?;
    let target_type = BackendValueType::Integer { signed: true, width: 32 };
    if source_type == target_type {
        return Ok(value);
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
