use crate::codegen::{
    BackendContractError, BackendInstruction, BackendValueId, BackendValueType, SymbolIdentity,
};
use crate::lexer::SourceSpan;
use crate::semantic::LanguageAction;

use super::super::SharedExpressionProvider;

/// Lowers the action `action` as a call of the function of the runtime that performs it.
pub(super) fn lower_runtime_call(
    provider: &mut SharedExpressionProvider<'_>,
    action: LanguageAction,
    arguments: Vec<BackendValueId>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let (symbol, result_type) = runtime_function(action).ok_or_else(|| {
        let message = "internal compiler error: no function of the runtime performs this action";
        super::super::super::errors::unsupported(span, message)
    })?;
    let arguments = normalize_runtime_arguments(provider, action, arguments, span, instructions)?;
    let result = provider.allocate();
    provider.remember_value(result, result_type);
    let callee = SymbolIdentity::external_raw(symbol)
        .map_err(|error| super::super::super::errors::unsupported(span, error.to_string()))?;
    instructions.push(BackendInstruction::Call { callee, arguments, result: Some(result), span });
    Ok(result)
}

/// REQ-STD-0014 and the actions on buffers: the function of the runtime that performs `action`, with the type of its result; `None` for an
/// action that no single function performs.
fn runtime_function(action: LanguageAction) -> Option<(&'static str, BackendValueType)> {
    use crate::runtime as rt;
    let (symbol, signed, width) = match action {
        LanguageAction::Flush => (rt::FLUSH_STDOUT_SYMBOL, true, 32),
        LanguageAction::Append => (rt::BUFFER_APPEND_SYMBOL, false, 8),
        LanguageAction::BufferLength => (rt::BUFFER_LENGTH_SYMBOL, true, 32),
        LanguageAction::Crc32 => (rt::BUFFER_CRC32_SYMBOL, true, 64),
        LanguageAction::Crc32Matches => (rt::BUFFER_CRC32_MATCHES_SYMBOL, true, 64),
        LanguageAction::ValidateFixedFrame => (rt::BUFFER_VALIDATE_FIXED_FRAME_SYMBOL, true, 64),
        _ => return None,
    };
    Some((symbol, BackendValueType::Integer { signed, width }))
}

fn normalize_runtime_arguments(
    provider: &mut SharedExpressionProvider<'_>,
    action: LanguageAction,
    mut arguments: Vec<BackendValueId>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Vec<BackendValueId>, BackendContractError> {
    match action {
        LanguageAction::Append => {
            let byte = arguments.get(1).copied().ok_or_else(|| {
                super::super::super::errors::unsupported(span, "append requires a byte")
            })?;
            arguments[1] = coerce_runtime_integer(
                provider,
                byte,
                BackendValueType::Integer { signed: false, width: 8 },
                span,
                instructions,
                "append byte type is unavailable",
            )?;
        }
        LanguageAction::Crc32
        | LanguageAction::Crc32Matches
        | LanguageAction::ValidateFixedFrame => {
            for argument in arguments.iter_mut().skip(1) {
                *argument = coerce_runtime_integer(
                    provider,
                    *argument,
                    BackendValueType::Integer { signed: true, width: 64 },
                    span,
                    instructions,
                    "runtime serialization argument type is unavailable",
                )?;
            }
        }
        _ => {}
    }
    Ok(arguments)
}

fn coerce_runtime_integer(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    target_type: BackendValueType,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
    missing_type_message: &'static str,
) -> Result<BackendValueId, BackendContractError> {
    let source_type = provider
        .value_type(value)
        .ok_or_else(|| super::super::super::errors::unsupported(span, missing_type_message))?;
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
