//! What a callee gets for each of its participants, and what comes back from it.

use crate::codegen::{
    BackendContractError, BackendInstruction, BackendLayout, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::Operand;

use super::super::errors::unsupported;
use super::super::lowered_callees::LoweredParameter;
use super::blocks::BodyLowering;
use super::homes::Stored;
use super::memory::Address;
use super::places::{Found, Spot};
use super::storage::Beside;
use super::transfers::Made;
use super::writer::FunctionWriter;

/// What a callee takes for one of its parameters.
pub(super) struct Handed {
    pub(super) value: BackendValueId,
    /// What comes back, and where to, when the callee does not get the place that is lent.
    back: Option<(Found, Back)>,
    /// The place that holds the bytes of the participant while the callee acts.
    beside: Option<Beside>,
}

enum Back {
    /// The word at the address that the callee took.
    Word(BackendValueType),
    Bytes(Address),
}

impl Handed {
    pub(super) fn only(value: BackendValueId) -> Self {
        Self { value, back: None, beside: None }
    }

    /// The dynamic object that `record` makes of what is handed over.
    /// REQ-CG-0012
    pub(super) fn into_object(self, record: impl FnOnce(BackendValueId) -> BackendValueId) -> Self {
        Self { value: record(self.value), ..self }
    }

    /// Whether the callee gets a place that is there for the call only.
    pub(super) fn is_apart(&self) -> bool {
        self.beside.is_some()
    }
}

impl BodyLowering<'_> {
    /// What `operand` is for the callee that takes it for `parameter`, and the place that takes
    /// back what was lent when the callee does not get that place itself.
    /// REQ-CG-0027, REQ-CG-0119
    pub(super) fn handed(
        &mut self,
        operand: &Operand,
        parameter: &LoweredParameter,
        span: SourceSpan,
    ) -> Result<Handed, BackendContractError> {
        let word = parameter.mode.lent_word(parameter.ty);
        let made = match (operand, word) {
            (Operand::Lent(place), _) => {
                let place = self.find(place, span)?;
                return self.writer.lent(place, parameter, span);
            }
            (_, Some(ty)) => {
                let value = self.operand(operand, span)?;
                return self.writer.in_a_place(value, ty, span).map(Handed::only);
            }
            (_, None) => self.participant(operand, span)?,
        };
        let held = operand.place().and_then(|place| place.slot(self.body));
        let is_secret = held.is_some_and(|held| self.writer.ends.holds_secret(held.owned()));
        let left = self.left_by(operand, &made);
        let handed = self.writer.given((made, is_secret), parameter, span)?;
        if let Some((held, place)) = left.filter(|_| handed.is_apart()) {
            self.writer.vacated(held, place, span)?;
        }
        Ok(handed)
    }
}

impl FunctionWriter<'_> {
    /// Lends the value at `place` to a callee that takes it for `parameter`.
    /// REQ-CG-0119
    pub(super) fn lent(
        &mut self,
        place: Found,
        parameter: &LoweredParameter,
        span: SourceSpan,
    ) -> Result<Handed, BackendContractError> {
        let place = self.reached(place, span)?;
        if let Some(ty) = parameter.mode.lent_word(parameter.ty) {
            return self.lent_word(place, ty, span);
        }
        if self.lies_apart(&place) {
            return self.lent_beside(place, span);
        }
        let made = self.value_at(place, span)?;
        self.given((made, false), parameter, span)
    }

    /// What a callee takes for `parameter` when it gets the value `made`.
    fn given(
        &mut self,
        (made, is_secret): (Made, bool),
        parameter: &LoweredParameter,
        span: SourceSpan,
    ) -> Result<Handed, BackendContractError> {
        match made {
            Made::Word(value) => {
                // The descriptor of a region and the handle of a buffer are words themselves.
                let is_word = matches!(
                    parameter.ty,
                    BackendValueType::Pointer | BackendValueType::Region { .. }
                );
                let takes_address = parameter.mode.layout().is_some() && !is_word;
                if takes_address || self.values.ty(value) != parameter.ty {
                    return Err(unsupported(span, "internal error: an argument of another type"));
                }
                Ok(Handed::only(value))
            }
            Made::Bytes(address) => self.aligned((address, is_secret), parameter, span),
            Made::Elements(elements) => {
                let array = self.copied_out(&elements);
                Ok(Handed::only(self.pointer(array, span)))
            }
            Made::Nothing => {
                let nowhere = self.frame_slot(BackendLayout::EMPTY, span);
                Ok(Handed::only(self.pointer(nowhere, span)))
            }
        }
    }

    /// Whether the bytes at `place` do not lie as a value of their type does.
    pub(super) fn lies_apart(&self, place: &Found) -> bool {
        match (&place.spot, place.stored) {
            (Spot::Elements(elements), _) => elements.plain.is_none(),
            (Spot::Memory(address), Stored::Bytes(layout)) => {
                address.alignment() < layout.alignment
            }
            _ => false,
        }
    }

    /// The address of the bytes at `address` for a callee, which reads them as a value of its
    /// type. Bytes that are not aligned for that go to a place that is.
    fn aligned(
        &mut self,
        (address, is_secret): (Address, bool),
        parameter: &LoweredParameter,
        span: SourceSpan,
    ) -> Result<Handed, BackendContractError> {
        let layout = parameter.mode.layout();
        let layout = layout
            .ok_or_else(|| unsupported(span, "internal error: an argument of another type"))?;
        if address.alignment() >= layout.alignment {
            return Ok(Handed::only(self.pointer(address, span)));
        }
        let beside = self.beside(layout, is_secret, span)?;
        self.copy(beside.place, address, span)?;
        let value = self.pointer(beside.place, span);
        Ok(Handed { value, back: None, beside: Some(beside) })
    }

    /// Lends the word at `place`: its own address when it lies at one, and otherwise a place that
    /// holds it while the callee acts.
    /// REQ-CG-0119
    fn lent_word(
        &mut self,
        place: Found,
        ty: BackendValueType,
        span: SourceSpan,
    ) -> Result<Handed, BackendContractError> {
        if place.stored != Stored::Word(ty) {
            return Err(unsupported(span, "internal error: an argument of another type"));
        }
        if let Spot::Memory(address) = place.spot
            && address.alignment() >= self.types.layout(place.held, span)?.alignment
        {
            return Ok(Handed::only(self.pointer(address, span)));
        }
        let word = self.word_at(&place, span)?;
        let value = self.in_a_place(word, ty, span)?;
        Ok(Handed { value, back: Some((place, Back::Word(ty))), beside: None })
    }

    fn in_a_place(
        &mut self,
        value: BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        if self.values.ty(value) != ty {
            return Err(unsupported(span, "internal error: an argument of another type"));
        }
        Ok(self.made(BackendValueType::Pointer, |result| {
            BackendInstruction::ScalarLoanMaterialize { result, value, ty, span }
        }))
    }

    /// Lends bytes that do not lie as a value of their type does: a place beside them holds them
    /// while the callee acts.
    /// REQ-CG-0076, REQ-CG-0119
    fn lent_beside(
        &mut self,
        place: Found,
        span: SourceSpan,
    ) -> Result<Handed, BackendContractError> {
        let (source, beside) = match (&place.spot, place.stored) {
            (Spot::Elements(elements), _) => (self.copied_out(elements), None),
            (Spot::Memory(there), Stored::Bytes(layout)) => {
                let is_secret = self.ends.holds_secret(place.held.owned());
                let beside = self.beside(layout, is_secret, span)?;
                self.copy(beside.place, *there, span)?;
                (beside.place, Some(beside))
            }
            _ => return Err(unsupported(span, "internal error: bytes without a place")),
        };
        let value = self.pointer(source, span);
        Ok(Handed { value, back: Some((place, Back::Bytes(source))), beside })
    }

    /// What the callee left in a place beside the participant goes back to it.
    /// REQ-CG-0119
    pub(super) fn comes_back(
        &mut self,
        handed: Handed,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let Handed { value: address, back, beside } = handed;
        match back {
            Some((place, Back::Word(ty))) => {
                let value = self.made(ty, |result| BackendInstruction::ScalarLoanLoad {
                    result,
                    address,
                    ty,
                    span,
                });
                self.put_word(&place, value, span)?;
            }
            Some((place, Back::Bytes(source))) => self.put(place, Made::Bytes(source), span)?,
            None => {}
        }
        beside.map_or(Ok(()), |beside| self.leave(beside, span))
    }
}
