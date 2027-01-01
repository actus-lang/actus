use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendValueId,
    BackendValueType, SymbolIdentity,
};
use crate::lexer::SourceSpan;

use super::super::super::bodies::{ConsoleCall, ConsoleValue};
use super::super::super::errors::unsupported;
use super::super::SharedExpressionProvider;

/// Lowers a console action. The value is the last argument, after the format when there is one.
/// REQ-STD-0026
pub(super) fn lower_print_call(
    provider: &mut SharedExpressionProvider<'_>,
    console: ConsoleCall,
    mut arguments: Vec<BackendValueId>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let value = arguments.pop().ok_or_else(|| unsupported(span, "print requires one value"))?;
    let kind =
        console_value(provider, value).ok_or_else(|| unsupported(span, "print value type"))?;
    let (symbol, parameter) = console
        .function(kind)
        .ok_or_else(|| unsupported(span, "print of an integer wider than 64 bits"))?;
    arguments.push(converted(provider, value, parameter, span, instructions));
    let result = provider.allocate_value(BackendValueType::Integer { signed: true, width: 32 });
    let callee = SymbolIdentity::external_raw(symbol)
        .map_err(|error| unsupported(span, error.to_string()))?;
    instructions.push(BackendInstruction::Call { callee, arguments, result: Some(result), span });
    Ok(result)
}

fn console_value(
    provider: &SharedExpressionProvider<'_>,
    value: BackendValueId,
) -> Option<ConsoleValue> {
    match provider.value_type(value)? {
        BackendValueType::Bool => Some(ConsoleValue::Bool),
        BackendValueType::Integer { signed, width } => {
            Some(ConsoleValue::Integer { signed, width })
        }
        BackendValueType::Pointer => {
            let is_buffer = provider.nominal_type(value).is_some_and(|ty| ty.name == "Buffer");
            Some(if is_buffer { ConsoleValue::Buffer } else { ConsoleValue::String })
        }
        _ => None,
    }
}

/// `value` as the type `parameter` of a function of the runtime.
fn converted(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    parameter: Option<BackendValueType>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let (Some(source_type), Some(target_type)) = (provider.value_type(value), parameter) else {
        return value;
    };
    if source_type == target_type {
        return value;
    }
    let result = provider.allocate_value(target_type);
    instructions.push(BackendInstruction::IntegerCast {
        result,
        source: value,
        source_type,
        target_type,
        span,
    });
    result
}
