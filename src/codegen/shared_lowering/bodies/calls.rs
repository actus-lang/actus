//! Calls: the callee performs its action with the participants, and what was lent comes back.

use crate::ast::{DispatchMode, TypeName};
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendReturnMode, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::{Argument, Place};
use crate::semantic::{Callee, LanguageAction, MethodId};

use super::super::errors::unsupported;
use super::super::lowered_callees::{GivenBack, LoweredCallee};
use super::arguments::Handed;
use super::blocks::BodyLowering;
use super::homes::Stored;
use super::objects::DynamicReceiver;
use super::places::Spot;
use super::storage::{Beside, ResultPlace};
use super::transfers::Made;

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
                let callee = self.callees.of(callable).ok_or_else(|| {
                    unsupported(span, "internal error: a callee without a symbol")
                })?;
                return self.performed((callee, None), arguments, result, span);
            }
            Callee::Dynamic { method } => return self.dynamic(method, arguments, result, span),
            Callee::Language(LanguageAction::MakeArray) => return self.new_array(result, span),
            Callee::Language(LanguageAction::Copy) => {
                return self.duplicate(arguments, result, span);
            }
            Callee::Language(LanguageAction::MakeArena) => return self.new_arena(result, span),
            Callee::Language(LanguageAction::EmptyArena) => {
                return self.emptied_arena(arguments, span);
            }
            Callee::Language(LanguageAction::Place) => {
                return self.placed(arguments, result, span);
            }
            Callee::Language(action) => self.action(*action, arguments, span)?,
            Callee::Bound { .. } => {
                return Err(unsupported(span, "internal error: a callee without a type"));
            }
        };
        let Some(result) = result else { return Ok(()) };
        let found = self.find(result, span)?;
        // A function of the runtime can give a number of another width than the action.
        let given = match found.stored {
            Stored::Word(ty @ BackendValueType::Integer { .. }) => {
                self.writer.converted(given, ty, span)
            }
            _ => given,
        };
        self.writer.put(found, Made::Word(given), span)
    }

    /// Calls the method `method` of the type of the dynamic object that is the first of
    /// `arguments`.
    /// REQ-CG-0012
    fn dynamic(
        &mut self,
        method: &MethodId,
        arguments: &[Argument],
        result: Option<&Place>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let receiver = arguments.first();
        let receiver = receiver
            .ok_or_else(|| unsupported(span, "internal error: a method without an object"))?;
        let (callee, object) = self.dynamic_method(method, &receiver.operand, span)?;
        self.performed((callee, Some(object)), arguments, result, span)
    }

    /// Calls the function of `callee`, or for a dynamic object the one of its own type, and puts
    /// what it gives at `result`.
    /// REQ-CG-0076, REQ-CG-0119, REQ-CG-0122
    fn performed(
        &mut self,
        (callee, object): (&LoweredCallee, Option<DynamicReceiver>),
        arguments: &[Argument],
        result: Option<&Place>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        if callee.parameters.len() != arguments.len() {
            return Err(unsupported(span, "internal error: a call without all its participants"));
        }
        let handed = arguments.iter().zip(&callee.parameters).skip(usize::from(object.is_some()));
        let handed =
            handed.map(|(Argument { operand, parameter }, lowered)| match parameter.dispatch {
                DispatchMode::Static => self.handed(operand, lowered, span),
                DispatchMode::Dynamic => self.object(operand, parameter.ty, span),
            });
        let handed = handed.collect::<Result<Vec<_>, _>>()?;
        let place = match (&callee.gives.passing, callee.gives.ty) {
            (_, None) => None,
            // The view of a buffer is its header, which lies in the frame of the caller.
            (BackendReturnMode::ReturnSlot { layout }, Some(BackendValueType::Pointer)) => {
                Some(ResultPlace::Header(self.writer.frame_slot(*layout, span)))
            }
            (BackendReturnMode::ReturnSlot { layout }, _) => {
                let operands = arguments.iter().map(|argument| &argument.operand);
                let operands = operands.collect::<Vec<_>>();
                Some(self.place_of_result(result, &operands, *layout, span)?)
            }
            _ => None,
        };
        // Nothing keeps the address of a place that is there for the call only.
        if handed.iter().any(Handed::is_apart) && self.keeps_view(&callee.gives) {
            return Err(unsupported(span, "internal error: a view of a part that is not aligned"));
        }
        let values = handed.iter().map(|handed| handed.value).collect();
        let given = self.called((callee, object), values, place, span)?;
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
    /// REQ-CG-0012, REQ-CG-0021, REQ-CG-0043, REQ-CG-0122
    fn called(
        &mut self,
        (callee, object): (&LoweredCallee, Option<DynamicReceiver>),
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
        let slot = place.as_ref().map(|place| self.writer.pointer(place.address(), span));
        if let Some(slot) = slot {
            values.insert(0, slot);
        }
        let result = ty.map(|ty| self.writer.values.allocate(ty));
        let (callee, arguments) = (callee.symbol.clone(), values);
        self.writer.instructions.push(match object {
            Some(object) => object.call(callee, arguments, result, span),
            None => BackendInstruction::Call { callee, arguments, result, span },
        });
        Ok(match (place, result) {
            (Some(ResultPlace::Beside(beside)), _) => Given::Beside(beside),
            (Some(ResultPlace::Header(_)), _) => slot.map_or(Given::Nothing, Given::Word),
            (_, Some(address)) if is_view => Given::View(address),
            (_, Some(word)) => Given::Word(word),
            (_, None) => Given::Nothing,
        })
    }

    /// Puts a second value like the observed one at `result`. Only a type whose values own nothing
    /// is duplicated, so the bytes are the value.
    /// REQ-CG-0005, REQ-CG-0064, REQ-COPY-0016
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
}
