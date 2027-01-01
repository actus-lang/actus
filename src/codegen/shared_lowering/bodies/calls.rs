//! Calls: the callee performs its action with the participants, and what was lent comes back.

use crate::ast::{HeldType, TypeId, TypeName};
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendReturnMode, BackendValueId, BackendValueType,
    SymbolIdentity,
};
use crate::lexer::SourceSpan;
use crate::mira::{Argument, Place};
use crate::semantic::{CallableId, Callee, LanguageAction};

use super::super::errors::unsupported;
use super::super::lowered_callees::{GivenBack, LoweredCallee};
use super::arguments::Handed;
use super::blocks::BodyLowering;
use super::console::{ConsoleCall, ConsoleValue};
use super::functions::not_lowered;
use super::homes::Stored;
use super::places::Spot;
use super::storage::{Beside, ResultPlace};
use super::transfers::Made;
use super::writer::FunctionWriter;

/// What a call gives back.
enum Given {
    /// The callee gives nothing, or has left the result at its place.
    Nothing,
    /// The callee has left the result in a place beside it.
    Beside(Beside),
    Word(BackendValueId),
    /// The address of what the result observes.
    View(BackendValueId),
}

impl BodyLowering<'_> {
    pub(super) fn call(
        &mut self,
        callee: &Callee,
        arguments: &[Argument],
        result: Option<&Place>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let given = match callee {
            Callee::Callable(callable) => {
                return self.performed(callable, arguments, result, span);
            }
            Callee::Language(LanguageAction::MakeArray) => return self.new_array(result, span),
            Callee::Language(LanguageAction::Copy) => {
                return self.duplicate(arguments, result, span);
            }
            Callee::Language(action) => self.action(*action, arguments, span)?,
            Callee::Dynamic { .. } => {
                return Err(not_lowered(span, "a method of a dynamic participant"));
            }
            Callee::Bound { .. } => {
                return Err(unsupported(span, "internal error: a callee without a type"));
            }
        };
        let Some(result) = result else { return Ok(()) };
        let found = self.find(result, span)?;
        self.writer.put(found, Made::Word(given), span)
    }

    /// Calls the function of `callable`, and puts what it gives at `result`.
    /// REQ-CG-0076, REQ-CG-0119, REQ-CG-0122
    fn performed(
        &mut self,
        callable: &CallableId,
        arguments: &[Argument],
        result: Option<&Place>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let callee = self.callees.of(callable);
        let callee =
            callee.ok_or_else(|| unsupported(span, "internal error: a callee without a symbol"))?;
        if callee.parameters.len() != arguments.len() {
            return Err(unsupported(span, "internal error: a call without all its participants"));
        }
        let handed = arguments.iter().zip(&callee.parameters);
        let handed =
            handed.map(|(argument, parameter)| self.handed(&argument.operand, parameter, span));
        let handed = handed.collect::<Result<Vec<_>, _>>()?;
        let place = match (&callee.gives.passing, callee.gives.ty) {
            (_, None) => None,
            (BackendReturnMode::ReturnSlot { .. }, Some(BackendValueType::Pointer)) => {
                return Err(not_lowered(span, "a view of a buffer as a result"));
            }
            (BackendReturnMode::ReturnSlot { layout }, _) => {
                Some(self.place_of_result(result, arguments, *layout, span)?)
            }
            _ => None,
        };
        // Nothing keeps the address of a place that is there for the call only.
        if handed.iter().any(Handed::is_apart) && self.keeps_view(&callee.gives) {
            return Err(unsupported(span, "internal error: a view of a part that is not aligned"));
        }
        let values = handed.iter().map(|handed| handed.value).collect();
        let given = self.called(callee, values, place, span)?;
        handed.into_iter().try_for_each(|handed| self.writer.comes_back(handed, span))?;
        match (given, result) {
            (Given::Beside(beside), result) => {
                if let Some(result) = result {
                    let found = self.find(result, span)?;
                    self.writer.put(found, Made::Bytes(beside.place), span)?;
                }
                self.writer.leave(beside, span)
            }
            (Given::Nothing, _) | (_, None) => Ok(()),
            (Given::Word(value), Some(result)) => {
                let found = self.find(result, span)?;
                self.writer.put(found, Made::Word(value), span)
            }
            (Given::View(value), Some(result)) => {
                let found = self.find(result, span)?;
                self.writer.put_word(&found, value, span)
            }
        }
    }

    /// Whether what a callee gives back can hold a view of one of its participants.
    fn keeps_view(&self, gives: &GivenBack) -> bool {
        let given = gives.type_name.as_ref();
        let given = given.map(|given| TypeName { reference_role: None, ..given.clone() });
        gives.passing == BackendReturnMode::View
            || given.is_some_and(|given| self.writer.types.layouts.holds_view(&given))
    }

    /// Calls `callee` with `values`. A result that is no word goes to `place`.
    /// REQ-CG-0043, REQ-CG-0122
    fn called(
        &mut self,
        callee: &LoweredCallee,
        mut values: Vec<BackendValueId>,
        place: Option<ResultPlace>,
        span: SourceSpan,
    ) -> Result<Given, BackendContractError> {
        let gives = &callee.gives;
        let is_view = gives.passing == BackendReturnMode::View;
        let ty = match (&place, is_view) {
            (Some(_), _) => None,
            (None, true) => Some(BackendValueType::Pointer),
            (None, false) => gives.ty,
        };
        if let Some(place) = &place {
            values.insert(0, self.writer.pointer(place.address(), span));
        }
        let result = ty.map(|ty| self.writer.values.allocate(ty));
        let (callee, arguments) = (callee.symbol.clone(), values);
        self.writer.instructions.push(BackendInstruction::Call { callee, arguments, result, span });
        Ok(match (place, result) {
            (Some(ResultPlace::Beside(beside)), _) => Given::Beside(beside),
            (_, Some(address)) if is_view => Given::View(address),
            (_, Some(word)) => Given::Word(word),
            (_, None) => Given::Nothing,
        })
    }

    /// Puts a second value like the observed one at `result`. Only a type whose values own nothing
    /// is duplicated, so the bytes are the value.
    /// REQ-CG-0064
    fn duplicate(
        &mut self,
        arguments: &[Argument],
        result: Option<&Place>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let (Some(observed), Some(result)) = (arguments.first(), result) else { return Ok(()) };
        let made = self.participant(&observed.operand, span)?;
        let found = self.find(result, span)?;
        self.writer.put(found, made, span)
    }

    /// An array whose bytes are all zero.
    /// REQ-CG-0123
    fn new_array(
        &mut self,
        result: Option<&Place>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let Some(result) = result else { return Ok(()) };
        let found = self.find(result, span)?;
        let found = self.writer.reached(found, span)?;
        match (&found.spot, found.stored) {
            (Spot::Memory(place), _) => {
                self.writer.zero(*place, span);
                Ok(())
            }
            (Spot::Nothing, _) => Ok(()),
            (_, Stored::Bytes(layout)) => {
                let beside = self.writer.frame_slot(layout, span);
                self.writer.zero(beside, span);
                self.writer.put(found, Made::Bytes(beside), span)
            }
            _ => Err(unsupported(span, "internal error: an array that is a word")),
        }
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
                self.writer.runtime_call(crate::runtime::FLUSH_STDOUT_SYMBOL, Vec::new(), span)
            }
            LanguageAction::SizeOf(measured) => {
                self.writer.measure(measured, |layout| layout.size, span)
            }
            LanguageAction::AlignOf(measured) => {
                self.writer.measure(measured, |layout| layout.alignment, span)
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
            .writer
            .console_value(value, argument.parameter.ty)
            .and_then(|written| console.function(written));
        let (symbol, parameter) =
            function.ok_or_else(|| unsupported(span, "print of an integer wider than 64 bits"))?;
        values.push(match parameter {
            Some(parameter) => self.writer.converted(value, parameter, span),
            None => value,
        });
        self.writer.runtime_call(symbol, values, span)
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
