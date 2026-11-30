use crate::codegen::{
    BackendContractError, BackendInstruction, BackendValueId, BackendValueType, SymbolIdentity,
};
use crate::lexer::SourceSpan;

use super::super::SharedExpressionProvider;

pub(super) fn lower_print_call(
    provider: &mut SharedExpressionProvider<'_>,
    callee: &str,
    source_arguments: &[crate::ast::Argument],
    mut arguments: Vec<BackendValueId>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let bool_index = if source_arguments.first().and_then(|argument| argument.name.as_deref())
        == Some("format")
    {
        Some(1)
    } else if source_arguments.first().and_then(|argument| argument.name.as_deref()) == Some("bool")
    {
        Some(0)
    } else {
        None
    };
    if let Some(index) = bool_index {
        normalize_bool_argument(provider, &mut arguments, index, span, instructions)?;
    }
    if source_arguments.first().and_then(|argument| argument.name.as_deref()) == Some("format") {
        let [format, value] = arguments.as_slice() else {
            return Err(super::super::super::errors::unsupported(
                span,
                "formatted print requires a format and one value",
            ));
        };
        let (format, value) = (*format, *value);
        let bool_value =
            source_arguments.get(1).and_then(|argument| argument.name.as_deref()) == Some("bool");
        let integer = if bool_value {
            None
        } else {
            integer_class(provider, value, span)?.map(|class| class.for_call(callee))
        };
        let symbol = format_symbol(callee, bool_value, integer);
        if let Some(integer) = integer {
            extend_integer_argument(provider, &mut arguments, 1, integer, span, instructions);
        }
        let value = arguments[1];
        return emit_print_call(provider, symbol, vec![format, value], span, instructions);
    }
    let label = source_arguments.first().and_then(|argument| argument.name.as_deref());
    lower_value_print(provider, callee, label, arguments, span, instructions)
}

fn lower_value_print(
    provider: &mut SharedExpressionProvider<'_>,
    callee: &str,
    label: Option<&str>,
    mut arguments: Vec<BackendValueId>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let [value] = arguments.as_slice() else {
        return Err(super::super::super::errors::unsupported(span, "print requires one value"));
    };
    // A boolean was already normalized to the 32-bit parameter of the boolean symbols.
    let integer = if label == Some("bool") {
        None
    } else {
        integer_class(provider, *value, span)?.map(|class| class.for_call(callee))
    };
    let symbol = print_symbol(provider, callee, *value, label, integer, span)?;
    if let Some(integer) = integer {
        extend_integer_argument(provider, &mut arguments, 0, integer, span, instructions);
    }
    emit_print_call(provider, symbol, arguments, span, instructions)
}

/// The runtime parameter an integer print argument is extended to. Values that
/// fit `i32` keep the original 32-bit entry point; every other integer goes
/// through the 64-bit signed or unsigned one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PrintInteger {
    Int32,
    Signed64,
    Unsigned64,
}

impl PrintInteger {
    fn for_type(signed: bool, width: u8, span: SourceSpan) -> Result<Self, BackendContractError> {
        match (signed, width) {
            (_, 65..) => Err(super::super::super::errors::unsupported(
                span,
                "print of an integer wider than 64 bits",
            )),
            (true, ..=32) | (false, ..=31) => Ok(Self::Int32),
            (true, _) => Ok(Self::Signed64),
            (false, _) => Ok(Self::Unsigned64),
        }
    }

    /// REQ-STD-0010: `print` and `eprint` write through the 64-bit entry points, which have
    /// no line ending; `println` and `eprintln` keep the class their entry points have.
    fn for_call(self, callee: &str) -> Self {
        match self {
            Self::Int32 if !adds_newline(callee) => Self::Signed64,
            other => other,
        }
    }

    fn runtime_type(self) -> BackendValueType {
        match self {
            Self::Int32 => BackendValueType::Integer { signed: true, width: 32 },
            Self::Signed64 => BackendValueType::Integer { signed: true, width: 64 },
            Self::Unsigned64 => BackendValueType::Integer { signed: false, width: 64 },
        }
    }
}

/// Classifies an integer print value, or returns `None` for any other type.
/// Plain `print(int:)` and `print(format:, int:)` share this classification.
fn integer_class(
    provider: &SharedExpressionProvider<'_>,
    value: BackendValueId,
    span: SourceSpan,
) -> Result<Option<PrintInteger>, BackendContractError> {
    match provider.value_type(value) {
        Some(BackendValueType::Integer { signed, width }) => {
            Ok(Some(PrintInteger::for_type(signed, width, span)?))
        }
        _ => Ok(None),
    }
}

/// REQ-STD-0010, REQ-STD-0001: picks the formatted-print runtime entry point for a value class;
/// `println` and `eprintln` end the line and `print` and `eprint` do not.
fn format_symbol(callee: &str, bool_value: bool, integer: Option<PrintInteger>) -> &'static str {
    use crate::runtime as rt;
    let stderr = is_stderr_call(callee);
    if !adds_newline(callee) {
        return match (stderr, bool_value, integer) {
            (false, true, _) => rt::WRITE_FORMAT_BOOL_SYMBOL,
            (true, true, _) => rt::WRITE_FORMAT_BOOL_STDERR_SYMBOL,
            (false, false, Some(PrintInteger::Unsigned64)) => rt::WRITE_FORMAT_U64_SYMBOL,
            (true, false, Some(PrintInteger::Unsigned64)) => rt::WRITE_FORMAT_U64_STDERR_SYMBOL,
            (false, false, _) => rt::WRITE_FORMAT_I64_SYMBOL,
            (true, false, _) => rt::WRITE_FORMAT_I64_STDERR_SYMBOL,
        };
    }
    match (stderr, bool_value, integer) {
        (false, true, _) => rt::PRINT_FORMAT_BOOL_SYMBOL,
        (true, true, _) => rt::PRINT_FORMAT_BOOL_STDERR_SYMBOL,
        (false, false, Some(PrintInteger::Signed64)) => rt::PRINT_FORMAT_I64_SYMBOL,
        (true, false, Some(PrintInteger::Signed64)) => rt::PRINT_FORMAT_I64_STDERR_SYMBOL,
        (false, false, Some(PrintInteger::Unsigned64)) => rt::PRINT_FORMAT_U64_SYMBOL,
        (true, false, Some(PrintInteger::Unsigned64)) => rt::PRINT_FORMAT_U64_STDERR_SYMBOL,
        (false, false, _) => rt::PRINT_FORMAT_INT_SYMBOL,
        (true, false, _) => rt::PRINT_FORMAT_INT_STDERR_SYMBOL,
    }
}

/// Sign- or zero-extends an integer print argument, by the signedness of its
/// own type, to the parameter of the chosen runtime print function.
fn extend_integer_argument(
    provider: &mut SharedExpressionProvider<'_>,
    arguments: &mut [BackendValueId],
    index: usize,
    integer: PrintInteger,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) {
    let Some(source) = arguments.get(index).copied() else { return };
    let Some(source_type) = provider.value_type(source) else { return };
    let target_type = integer.runtime_type();
    if source_type == target_type {
        return;
    }
    let widened = provider.allocate();
    provider.remember_value(widened, target_type);
    instructions.push(BackendInstruction::IntegerCast {
        result: widened,
        source,
        source_type,
        target_type,
        span,
    });
    arguments[index] = widened;
}

fn normalize_bool_argument(
    provider: &mut SharedExpressionProvider<'_>,
    arguments: &mut [BackendValueId],
    index: usize,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let Some(source) = arguments.get(index).copied() else {
        return Err(super::super::super::errors::unsupported(span, "boolean output value missing"));
    };
    if provider.value_type(source) != Some(BackendValueType::Bool) {
        return Ok(());
    }
    let target_type = BackendValueType::Integer { signed: true, width: 32 };
    let converted = provider.allocate();
    provider.remember_value(converted, target_type);
    instructions.push(BackendInstruction::IntegerCast {
        result: converted,
        source,
        source_type: BackendValueType::Bool,
        target_type,
        span,
    });
    arguments[index] = converted;
    Ok(())
}

fn emit_print_call(
    provider: &mut SharedExpressionProvider<'_>,
    symbol: &str,
    arguments: Vec<BackendValueId>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let result = provider.allocate();
    let ty = BackendValueType::Integer { signed: true, width: 32 };
    provider.remember_value(result, ty);
    let callee = SymbolIdentity::external_raw(symbol)
        .map_err(|error| super::super::super::errors::unsupported(span, error.to_string()))?;
    instructions.push(BackendInstruction::Call { callee, arguments, result: Some(result), span });
    Ok(result)
}

/// Whether a console call writes to standard error: `eprint` and `eprintln`.
fn is_stderr_call(callee: &str) -> bool {
    matches!(callee, "eprint" | "eprintln")
}

/// Whether a console call ends its line: `println` and `eprintln`.
fn adds_newline(callee: &str) -> bool {
    matches!(callee, "println" | "eprintln")
}

/// REQ-STD-0001, REQ-STD-0002, REQ-STD-0010: the runtime symbol of one console call. `println`
/// and `eprintln` call the line symbols; `print` and `eprint` call the symbols that write
/// exactly the bytes of the value.
fn print_symbol(
    provider: &SharedExpressionProvider<'_>,
    callee: &str,
    value: BackendValueId,
    label: Option<&str>,
    integer: Option<PrintInteger>,
    span: SourceSpan,
) -> Result<&'static str, BackendContractError> {
    use crate::runtime as rt;
    let (stderr, line) = (is_stderr_call(callee), adds_newline(callee));
    if label == Some("bool") {
        return Ok(match (stderr, line) {
            (false, true) => rt::PRINT_BOOL_SYMBOL,
            (true, true) => rt::PRINT_BOOL_STDERR_SYMBOL,
            (false, false) => rt::WRITE_BOOL_SYMBOL,
            (true, false) => rt::WRITE_BOOL_STDERR_SYMBOL,
        });
    }
    match provider.value_type(value) {
        Some(BackendValueType::Integer { .. }) => Ok(integer_symbol(integer, stderr, line)),
        Some(BackendValueType::Pointer)
            if provider.nominal_type(value).is_some_and(|ty| ty.name == "Buffer") =>
        {
            Ok(match (stderr, line) {
                (true, true) => rt::PRINT_LINE_BUFFER_STDERR_SYMBOL,
                (true, false) => rt::PRINT_BUFFER_STDERR_SYMBOL,
                (false, true) => rt::PRINT_LINE_BUFFER_STDOUT_SYMBOL,
                (false, false) => rt::PRINT_BUFFER_STDOUT_SYMBOL,
            })
        }
        Some(BackendValueType::Pointer) => Ok(match (stderr, line) {
            (false, true) => rt::PRINT_STRING_SYMBOL,
            (true, true) => rt::PRINT_STRING_STDERR_SYMBOL,
            (false, false) => rt::WRITE_STRING_STDOUT_SYMBOL,
            (true, false) => rt::WRITE_STRING_STDERR_SYMBOL,
        }),
        _ => Err(super::super::super::errors::unsupported(span, "print value type")),
    }
}

/// The runtime symbol that writes one integer: the line symbols for `println` and `eprintln`, and
/// the 64-bit symbols without a line ending for `print` and `eprint`.
fn integer_symbol(integer: Option<PrintInteger>, stderr: bool, line: bool) -> &'static str {
    use crate::runtime as rt;
    match (integer, stderr, line) {
        (Some(PrintInteger::Unsigned64), false, true) => rt::PRINT_U64_SYMBOL,
        (Some(PrintInteger::Unsigned64), true, true) => rt::PRINT_U64_STDERR_SYMBOL,
        (Some(PrintInteger::Signed64), false, true) => rt::PRINT_I64_SYMBOL,
        (Some(PrintInteger::Signed64), true, true) => rt::PRINT_I64_STDERR_SYMBOL,
        (_, false, true) => rt::PRINT_INT_SYMBOL,
        (_, true, true) => rt::PRINT_INT_STDERR_SYMBOL,
        (Some(PrintInteger::Unsigned64), false, false) => rt::WRITE_U64_SYMBOL,
        (Some(PrintInteger::Unsigned64), true, false) => rt::WRITE_U64_STDERR_SYMBOL,
        (_, false, false) => rt::WRITE_I64_SYMBOL,
        (_, true, false) => rt::WRITE_I64_STDERR_SYMBOL,
    }
}
