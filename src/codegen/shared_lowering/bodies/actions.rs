//! The actions that the language performs: console output, the size of a type, and what the
//! functions of the runtime do with a buffer.

use crate::ast::{DeclarationIdentity, HeldType, TypeId};
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendLayout, BackendValueId, BackendValueType,
    SymbolIdentity,
};
use crate::lexer::SourceSpan;
use crate::mira::Argument;
use crate::runtime as rt;
use crate::semantic::LanguageAction;

use super::super::errors::unsupported;
use super::blocks::BodyLowering;
use super::console::{ConsoleCall, ConsoleValue};
use super::writer::FunctionWriter;

/// What a function of the runtime says about its action.
pub(super) const STATUS: BackendValueType = BackendValueType::Integer { signed: true, width: 32 };

/// The function of the runtime that performs `action`, the type of its result, and the type of the
/// numbers that it takes.
/// REQ-STD-0014
fn runtime_function(
    action: LanguageAction,
) -> Option<(&'static str, BackendValueType, BackendValueType)> {
    const BYTE: BackendValueType = BackendValueType::Integer { signed: false, width: 8 };
    const WIDE: BackendValueType = BackendValueType::Integer { signed: true, width: 64 };
    Some(match action {
        LanguageAction::Flush => (rt::FLUSH_STDOUT_SYMBOL, STATUS, STATUS),
        LanguageAction::Append => (rt::BUFFER_APPEND_SYMBOL, BYTE, BYTE),
        LanguageAction::BufferLength => (rt::BUFFER_LENGTH_SYMBOL, STATUS, STATUS),
        LanguageAction::Crc32 => (rt::BUFFER_CRC32_SYMBOL, WIDE, WIDE),
        LanguageAction::Crc32Matches => (rt::BUFFER_CRC32_MATCHES_SYMBOL, WIDE, WIDE),
        LanguageAction::ValidateFixedFrame => (rt::BUFFER_VALIDATE_FIXED_FRAME_SYMBOL, WIDE, WIDE),
        _ => return None,
    })
}

impl BodyLowering<'_> {
    pub(super) fn action(
        &mut self,
        action: LanguageAction,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        match action {
            LanguageAction::Print { stream, newline, form } => {
                return self.printed(ConsoleCall { stream, newline, form }, arguments, span);
            }
            LanguageAction::SizeOf(measured) => {
                return self.writer.measure(measured, |layout| layout.size, span);
            }
            LanguageAction::AlignOf(measured) => {
                return self.writer.measure(measured, |layout| layout.alignment, span);
            }
            _ => {}
        }
        let given = arguments.iter().map(|argument| self.operand(&argument.operand, span));
        let given = given.collect::<Result<Vec<_>, _>>()?;
        if action == LanguageAction::RawSlice {
            return self.writer.window(&given, span);
        }
        let (symbol, result, number) = runtime_function(action)
            .ok_or_else(|| unsupported(span, "internal error: an action without a function"))?;
        // The first participant is the buffer, and every other one is a number.
        let given = given.into_iter().enumerate().map(|(place, value)| match place {
            0 => value,
            _ => self.writer.converted(value, number, span),
        });
        let given = given.collect();
        self.writer.runtime_call(symbol, given, result, span)
    }

    /// Writes the last one of `arguments` to the console. A format stands before it.
    /// REQ-STD-0026
    fn printed(
        &mut self,
        console: ConsoleCall,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let values = arguments.iter().map(|argument| self.operand(&argument.operand, span));
        let mut values = values.collect::<Result<Vec<_>, _>>()?;
        let written = values.pop().zip(arguments.last());
        let (value, argument) =
            written.ok_or_else(|| unsupported(span, "print requires one value"))?;
        let function = self
            .writer
            .console_value(value, argument.parameter.ty)
            .and_then(|written| console.function(written));
        let (symbol, parameter) =
            function.ok_or_else(|| unsupported(span, "print of an integer wider than 64 bits"))?;
        values.push(match parameter {
            Some(parameter) => self.writer.converted(value, parameter, span),
            None => value,
        });
        self.writer.runtime_call(symbol, values, STATUS, span)
    }
}

impl FunctionWriter<'_> {
    fn console_value(&self, value: BackendValueId, ty: TypeId) -> Option<ConsoleValue> {
        match self.values.ty(value) {
            BackendValueType::Bool => Some(ConsoleValue::Bool),
            BackendValueType::Integer { signed, width } => {
                Some(ConsoleValue::Integer { signed, width })
            }
            BackendValueType::Pointer => match ty.declaration().identity() {
                DeclarationIdentity::Builtin { name } if name == "String" => {
                    Some(ConsoleValue::String)
                }
                DeclarationIdentity::Builtin { name } if name == "Buffer" => {
                    Some(ConsoleValue::Buffer)
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Calls the function `symbol` of the runtime, which gives a value of the type `result`.
    pub(super) fn runtime_call(
        &mut self,
        symbol: &str,
        arguments: Vec<BackendValueId>,
        result: BackendValueType,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let callee = SymbolIdentity::external_raw(symbol)
            .map_err(|error| unsupported(span, error.to_string()))?;
        Ok(self.made(result, |result| BackendInstruction::Call {
            callee,
            arguments,
            result: Some(result),
            span,
        }))
    }

    /// The size or the alignment of a value of the type `measured`, as `number` reads its layout.
    fn measure(
        &mut self,
        measured: HeldType,
        number: impl FnOnce(BackendLayout) -> u32,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let layout = self.types.layouts.layout_for(&self.types.named(measured, span));
        let layout =
            layout.ok_or_else(|| unsupported(span, "internal error: a type without a layout"))?;
        let (ty, value) =
            (BackendValueType::Integer { signed: false, width: 64 }, u64::from(number(layout)));
        Ok(self.made(ty, |result| BackendInstruction::Constant { result, ty, value, span }))
    }
}
