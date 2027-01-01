//! Calls: the callee performs its action with the participants, and what was lent comes back.

use crate::ast::{HeldType, TypeId};
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendPassingMode, BackendValueId, BackendValueType,
    SymbolIdentity,
};
use crate::lexer::SourceSpan;
use crate::mira::{Argument, Operand, Place};
use crate::semantic::{CallableId, Callee, LanguageAction};

use super::super::errors::unsupported;
use super::blocks::BodyLowering;
use super::console::{ConsoleCall, ConsoleValue};
use super::functions::not_lowered;

impl BodyLowering<'_> {
    pub(super) fn call(
        &mut self,
        callee: &Callee,
        arguments: &[Argument],
        result: Option<&Place>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let given = match callee {
            Callee::Callable(callable) => self.performed(callable, arguments, span)?,
            Callee::Language(action) => Some(self.action(*action, arguments, span)?),
            Callee::Dynamic { .. } => {
                return Err(not_lowered(span, "a method of a dynamic participant"));
            }
            Callee::Bound { .. } => {
                return Err(unsupported(span, "internal error: a callee without a type"));
            }
        };
        let Some(result) = result else { return Ok(()) };
        let given =
            given.ok_or_else(|| unsupported(span, "internal error: a call that gives nothing"))?;
        self.put(result, given, span)
    }

    /// Calls the function of `callable`. A word that is lent lies in a place while the callee
    /// acts, and the participant holds what the callee left there.
    /// REQ-CG-0119
    fn performed(
        &mut self,
        callable: &CallableId,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<Option<BackendValueId>, BackendContractError> {
        let callee = self.callees.of(callable);
        let callee =
            callee.ok_or_else(|| unsupported(span, "internal error: a callee without a symbol"))?;
        if callee.parameters.len() != arguments.len() {
            return Err(unsupported(span, "internal error: a call without all its participants"));
        }
        let (mut values, mut lent) = (Vec::new(), Vec::new());
        for (argument, parameter) in arguments.iter().zip(&callee.parameters) {
            let value = self.operand(&argument.operand, span)?;
            if self.values.ty(value) != parameter.ty {
                return Err(unsupported(span, "internal error: an argument of another type"));
            }
            let Some(ty) = parameter.mode.lent_word(parameter.ty) else {
                if parameter.mode != BackendPassingMode::Direct {
                    return Err(not_lowered(span, "a participant that is no scalar"));
                }
                values.push(value);
                continue;
            };
            let address = self.made(BackendValueType::Pointer, |result| {
                BackendInstruction::ScalarLoanMaterialize { result, value, ty, span }
            });
            values.push(address);
            if let Operand::Lent(place) = &argument.operand {
                lent.push((place, address, ty));
            }
        }
        let result = callee.gives.ty.map(|ty| self.values.allocate(ty));
        let (callee, arguments) = (callee.symbol.clone(), values);
        self.instructions.push(BackendInstruction::Call { callee, arguments, result, span });
        for (place, address, ty) in lent {
            let back = self.made(ty, |result| BackendInstruction::ScalarLoanLoad {
                result,
                address,
                ty,
                span,
            });
            self.put(place, back, span)?;
        }
        Ok(result)
    }

    fn action(
        &mut self,
        action: LanguageAction,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        match action {
            LanguageAction::Print { stream, newline, form } => {
                self.printed(ConsoleCall { stream, newline, form }, arguments, span)
            }
            LanguageAction::Flush => {
                self.runtime_call(crate::runtime::FLUSH_STDOUT_SYMBOL, Vec::new(), span)
            }
            LanguageAction::SizeOf(measured) => self.measure(measured, |layout| layout.size, span),
            LanguageAction::AlignOf(measured) => {
                self.measure(measured, |layout| layout.alignment, span)
            }
            _ => Err(not_lowered(span, "an action on a buffer, a box or an arena")),
        }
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
            .console_value(value, argument.parameter.ty)
            .and_then(|written| console.function(written));
        let (symbol, parameter) =
            function.ok_or_else(|| unsupported(span, "print of an integer wider than 64 bits"))?;
        values.push(match parameter {
            Some(parameter) => self.converted(value, parameter, span),
            None => value,
        });
        self.runtime_call(symbol, values, span)
    }

    fn console_value(&self, value: BackendValueId, ty: TypeId) -> Option<ConsoleValue> {
        match self.values.ty(value) {
            BackendValueType::Bool => Some(ConsoleValue::Bool),
            BackendValueType::Integer { signed, width } => {
                Some(ConsoleValue::Integer { signed, width })
            }
            BackendValueType::Pointer => match ty.declaration().identity() {
                crate::ast::DeclarationIdentity::Builtin { name } if name == "String" => {
                    Some(ConsoleValue::String)
                }
                crate::ast::DeclarationIdentity::Builtin { name } if name == "Buffer" => {
                    Some(ConsoleValue::Buffer)
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Calls the function `symbol` of the runtime, which gives a status.
    fn runtime_call(
        &mut self,
        symbol: &str,
        arguments: Vec<BackendValueId>,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let callee = SymbolIdentity::external_raw(symbol)
            .map_err(|error| unsupported(span, error.to_string()))?;
        let status = BackendValueType::Integer { signed: true, width: 32 };
        Ok(self.made(status, |result| BackendInstruction::Call {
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
        number: impl FnOnce(crate::codegen::BackendLayout) -> u32,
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
