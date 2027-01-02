//! Values that go from one place to another: what an action takes, and where it leaves it.

use crate::ast::{HeldType, Holding};
use crate::codegen::{BackendContractError, BackendValueId};
use crate::lexer::SourceSpan;
use crate::mira::{Constant, Operand, Place};

use super::super::errors::unsupported;
use super::blocks::BodyLowering;
use super::elements::PackedElements;
use super::homes::{Home, Stored, required_word};
use super::memory::Address;
use super::places::{Found, Spot};
use super::writer::FunctionWriter;

/// A value that is ready for an action.
pub(super) enum Made {
    /// A value without bytes.
    Nothing,
    Word(BackendValueId),
    /// The bytes at the address.
    Bytes(Address),
    /// The elements of an array field of a pack.
    Elements(PackedElements),
}

impl BodyLowering<'_> {
    /// The value that `operand` is for an action.
    pub(super) fn participant(
        &mut self,
        operand: &Operand,
        span: SourceSpan,
    ) -> Result<Made, BackendContractError> {
        match operand {
            Operand::Constant(Constant::Nothing { .. }) => Ok(Made::Nothing),
            Operand::Constant(constant) => self.writer.constant(constant, span).map(Made::Word),
            Operand::Read(place)
            | Operand::HandedOver(place)
            | Operand::Observed(place)
            | Operand::Lent(place) => {
                let found = self.find(place, span)?;
                self.writer.value_at(found, span)
            }
        }
    }

    /// The word that `operand` is for an action on scalars.
    pub(super) fn operand(
        &mut self,
        operand: &Operand,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        match self.participant(operand, span)? {
            Made::Word(value) => Ok(value),
            _ => Err(unsupported(span, "internal error: a value that is no word")),
        }
    }

    /// Whether an assignment of `operand` to `target` says what the target observes or is lent,
    /// and does not change the value that it stands for.
    /// REQ-CG-0043
    fn is_bound(
        &self,
        target: &Place,
        operand: &Operand,
        span: SourceSpan,
    ) -> Result<bool, BackendContractError> {
        let (stored, held) = match target.path.last() {
            Some(last) => (self.writer.types.stored_in_slot(last.held, span)?, last.held),
            None => {
                let whole = self.home(target.local, span)?;
                (whole.stored, whole.held)
            }
        };
        let is_named = held.holding == Holding::Observed || matches!(operand, Operand::Lent(_));
        Ok(matches!(stored, Stored::View(_)) && is_named)
    }

    /// `operand` itself goes to `target`.
    /// REQ-CG-0034
    pub(super) fn transfer(
        &mut self,
        target: &Place,
        operand: &Operand,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        if self.change_blocks(target, operand, span)? {
            return Ok(());
        }
        if self.is_bound(target, operand, span)? {
            let address = self.reference(operand, span)?;
            let found = self.find(target, span)?;
            return self.writer.put_word(&found, address, span);
        }
        let made = self.participant(operand, span)?;
        let left = self.left_by(operand, &made);
        let found = self.find(target, span)?;
        self.writer.put(found, made, span)?;
        left.map_or(Ok(()), |(held, place)| self.writer.vacated(held, place, span))
    }

    /// The place that the value of `operand` leaves when `made` goes somewhere else.
    /// REQ-CLEAN-0108
    pub(super) fn left_by(&self, operand: &Operand, made: &Made) -> Option<(HeldType, Address)> {
        match (operand, made) {
            (Operand::HandedOver(place), Made::Bytes(address)) => {
                place.slot(self.body).map(|held| (held, *address))
            }
            _ => None,
        }
    }

    /// A large value changes its participant without a copy: its block goes over, and the
    /// participant that held the value takes the other block.
    /// REQ-CG-0026, REQ-CLEAN-0084
    fn change_blocks(
        &mut self,
        target: &Place,
        operand: &Operand,
        span: SourceSpan,
    ) -> Result<bool, BackendContractError> {
        let Operand::HandedOver(source) = operand else { return Ok(false) };
        let has_block = |place: &Place| {
            place.path.is_empty() && matches!(self.homes.get(place.local.0), Some(Home::Block(_)))
        };
        if !(has_block(source) && has_block(target)) {
            return Ok(false);
        }
        let (given, other) =
            (self.writer.held_by(source.local, span)?, self.writer.held_by(target.local, span)?);
        self.writer.held.insert(target.local, given);
        self.writer.held.insert(source.local, other);
        Ok(true)
    }

    /// The address of the value that `operand` observes or lends. Who holds it reads and writes
    /// the value as one of its type, so the address is aligned for that.
    /// REQ-CG-0043
    pub(super) fn reference(
        &mut self,
        operand: &Operand,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let place = operand
            .place()
            .ok_or_else(|| unsupported(span, "internal error: a view of no participant"))?;
        let found = self.find(place, span)?;
        // A buffer is the address of what the runtime keeps for it already.
        let is_address =
            matches!(found.stored, Stored::View(_)) || found.held.language_name() == Some("Buffer");
        if is_address {
            return self.writer.word_at(&found, span);
        }
        let address = match found.spot {
            Spot::Memory(address) => Some(address),
            Spot::Elements(elements) => elements.plain,
            _ => None,
        };
        let address =
            address.ok_or_else(|| unsupported(span, "internal error: a view of a word"))?;
        if address.alignment() < self.writer.types.layout(found.held.owned(), span)?.alignment {
            return Err(unsupported(span, "internal error: a view of a part that is not aligned"));
        }
        Ok(self.writer.pointer(address, span))
    }
}

impl FunctionWriter<'_> {
    /// The value at `found`. What is observed or lent is the value, not the address of it.
    pub(super) fn value_at(
        &mut self,
        found: Found,
        span: SourceSpan,
    ) -> Result<Made, BackendContractError> {
        let found = self.reached(found, span)?;
        Ok(match found.stored {
            Stored::Nothing => Made::Nothing,
            Stored::Word(_) | Stored::Header(_) => Made::Word(self.word_at(&found, span)?),
            Stored::Bytes(_) => match found.spot {
                Spot::Memory(address) => Made::Bytes(address),
                Spot::Elements(elements) => match elements.plain {
                    Some(place) => Made::Bytes(place),
                    None => Made::Elements(elements),
                },
                _ => return Err(unsupported(span, "internal error: bytes without a place")),
            },
            Stored::View(_) => {
                return Err(unsupported(span, "internal error: a view that was not followed"));
            }
        })
    }

    /// The word that the slot at `found` holds.
    pub(super) fn word_at(
        &mut self,
        found: &Found,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        match &found.spot {
            Spot::Held(local) => self.held_by(*local, span),
            Spot::Word(value) | Spot::Buffer(value) => Ok(*value),
            Spot::Memory(address) if matches!(found.stored, Stored::Header(_)) => {
                Ok(self.pointer(*address, span))
            }
            Spot::Memory(address) => {
                let ty = required_word(found.stored, span)?;
                let layout = self.types.layout(found.held, span)?;
                Ok(self.load(*address, (ty, layout), span))
            }
            Spot::Bits(number) => Ok(number.read(&mut self.values, &mut self.instructions)),
            Spot::Element(run) => Ok(run.read(&mut self.values, &mut self.instructions)),
            Spot::Byte(byte) => self.read_byte(*byte, found.held, span),
            Spot::Nothing | Spot::Elements(_) => {
                Err(unsupported(span, "internal error: a value that is no word"))
            }
        }
    }

    /// The slot at `found` holds the word `value` from now on.
    pub(super) fn put_word(
        &mut self,
        found: &Found,
        value: BackendValueId,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        if self.values.ty(value) != required_word(found.stored, span)? {
            return Err(unsupported(span, "internal error: a value of another type"));
        }
        match &found.spot {
            Spot::Held(local) => {
                self.held.insert(*local, value);
            }
            Spot::Memory(slot) => {
                if let Stored::Header(layout) = found.stored {
                    return self.copy(*slot, Address::of(value, layout), span);
                }
                let (address, layout) = (slot, self.types.layout(found.held, span)?);
                self.store(*address, (value, layout), span);
            }
            Spot::Bits(number) => {
                number.write(&mut self.values, value, &mut self.instructions);
            }
            Spot::Element(run) => run.write(&mut self.values, value, &mut self.instructions),
            Spot::Byte(byte) => self.write_byte(*byte, value, span)?,
            Spot::Buffer(lent) => self.replace_buffer(*lent, value, span)?,
            Spot::Nothing | Spot::Word(_) | Spot::Elements(_) => {
                return Err(unsupported(span, "internal error: a word without a place"));
            }
        }
        Ok(())
    }

    /// The place at `found` holds `made` from now on. Where the place is observed or lent, the
    /// value goes to the place that it stands for.
    pub(super) fn put(
        &mut self,
        found: Found,
        made: Made,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let found = self.reached(found, span)?;
        match (made, &found.spot) {
            (Made::Nothing, Spot::Nothing) => Ok(()),
            (Made::Word(value), _) => self.put_word(&found, value, span),
            (Made::Bytes(source), Spot::Memory(target)) => self.copy(*target, source, span),
            (Made::Elements(elements), Spot::Memory(target)) => {
                let source = self.copied_out(&elements);
                self.copy(*target, source, span)
            }
            (made, Spot::Elements(elements)) => {
                let source = match made {
                    Made::Bytes(source) => source,
                    Made::Elements(source) => self.copied_out(&source),
                    Made::Nothing | Made::Word(_) => {
                        return Err(unsupported(span, "internal error: an array without bytes"));
                    }
                };
                match elements.plain {
                    Some(target) => self.copy(target, source, span),
                    None => {
                        self.copied_in(elements, source);
                        Ok(())
                    }
                }
            }
            _ => Err(unsupported(span, "internal error: a value in a place of another kind")),
        }
    }
}
