//! Where a place lies: the way from a participant to a part of its value.

use crate::ast::{HeldType, TypeName};
use crate::codegen::{
    BackendContractError, BackendEnumLayout, BackendInstruction, BackendLayout, BackendValueId,
    BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::{LocalId, Part, Place, Projection};

use super::super::errors::unsupported;
use super::actions::STATUS;
use super::bits::{BitRun, PackedNumber};
use super::blocks::BodyLowering;
use super::buffers::BufferByte;
use super::elements::PackedElements;
use super::homes::{Home, Stored, Viewed, required_word};
use super::memory::Address;
use super::writer::FunctionWriter;

/// What the value of a place lies in.
#[derive(Clone)]
pub(super) enum Spot {
    /// A value without bytes lies nowhere.
    Nothing,
    /// The word that the participant is.
    Held(LocalId),
    /// A word that has been read.
    Word(BackendValueId),
    Memory(Address),
    /// A number in the bits of a pack.
    Bits(PackedNumber),
    /// An array in the bits of a pack, or one element of it.
    Elements(PackedElements),
    Element(BitRun),
    Byte(BufferByte),
    /// A buffer that is lent, by the address of what the runtime keeps for it.
    Buffer(BackendValueId),
}

/// A place while the instructions of an action are written.
#[derive(Clone)]
pub(super) struct Found {
    pub(super) spot: Spot,
    /// How the slot at the end of the way holds its value.
    pub(super) stored: Stored,
    pub(super) held: HeldType,
}

impl BodyLowering<'_> {
    /// Finds `place`. The program stops where the place has no such element.
    /// REQ-CG-0003, REQ-CG-0121
    pub(super) fn find(
        &mut self,
        place: &Place,
        span: SourceSpan,
    ) -> Result<Found, BackendContractError> {
        let mut found = self.home(place.local, span)?;
        for projection in &place.path {
            found = self.step(found, projection, span)?;
        }
        Ok(found)
    }

    /// Where the whole value of `local` lies.
    /// REQ-CG-0118
    pub(super) fn home(
        &self,
        local: LocalId,
        span: SourceSpan,
    ) -> Result<Found, BackendContractError> {
        let declared = self.body.local(local).zip(self.homes.get(local.0));
        let (declared, home) =
            declared.ok_or_else(|| unsupported(span, "internal error: no such local"))?;
        let spot = match home {
            Home::Nothing => Spot::Nothing,
            Home::Word(..) => Spot::Held(local),
            Home::Place(_, layout) => {
                let base = self.addresses.get(&local).copied();
                let base = base
                    .ok_or_else(|| unsupported(span, "internal error: a local without a place"))?;
                Spot::Memory(Address::of(base, *layout))
            }
            Home::Block(layout) | Home::Arena(layout) => {
                Spot::Memory(Address::of(self.writer.held_by(local, span)?, *layout))
            }
        };
        let (stored, held) = (home.stored(), declared.held());
        let held = if matches!(stored, Stored::View(_)) { held } else { held.owned() };
        Ok(Found { spot, stored, held })
    }

    /// The part of the value of `whole` that `projection` leads to.
    fn step(
        &mut self,
        whole: Found,
        projection: &Projection,
        span: SourceSpan,
    ) -> Result<Found, BackendContractError> {
        let Part::Element { index } = projection.part else {
            return self.writer.part(whole, projection, span);
        };
        // The span of the number is the one of the element.
        let written = self.body.local(index).map_or(span, |index| index.span);
        let whole = self.writer.reached(whole, span)?;
        let number = self.find(&Place::whole(index), span)?;
        let number = self.writer.word_at(&number, span)?;
        self.writer.element(&whole, (number, written), projection.held, span)
    }
}

impl FunctionWriter<'_> {
    /// The part of the value of `whole` that `projection` leads to, which is no element.
    pub(super) fn part(
        &mut self,
        whole: Found,
        projection: &Projection,
        span: SourceSpan,
    ) -> Result<Found, BackendContractError> {
        let whole = self.reached(whole, span)?;
        let held = projection.held;
        let owner = self.types.named(whole.held.owned(), span);
        let spot = match &projection.part {
            Part::Field { name } => self.field(&whole, (&owner, name), span)?,
            Part::Payload { variant, slot } => {
                return self.payload(whole, (*variant, *slot), held, span);
            }
            Part::Element { .. } => {
                return Err(unsupported(span, "internal error: an element without a number"));
            }
            Part::Contents => {
                let layout = self.types.layout(held, span)?;
                Spot::Memory(Address::of(self.word_at(&whole, span)?, layout))
            }
        };
        let stored = self.types.stored_in_slot(held, span)?;
        Ok(Found {
            spot: if stored == Stored::Nothing { Spot::Nothing } else { spot },
            stored,
            held,
        })
    }

    /// The element of the array at `whole` with the number `number`, which is written at `written`.
    /// REQ-CG-0003, REQ-CG-0006, REQ-CG-0068
    pub(super) fn element(
        &mut self,
        whole: &Found,
        (number, written): (BackendValueId, SourceSpan),
        held: HeldType,
        span: SourceSpan,
    ) -> Result<Found, BackendContractError> {
        let spot = match &whole.spot {
            Spot::Elements(elements) => {
                self.require_element(
                    number,
                    (elements.capacity, "pack array index is outside the declared capacity"),
                    written,
                )?;
                let index = self.converted(number, PackedElements::INDEX, span);
                let run = elements.element(index, &mut self.values, &mut self.instructions);
                Spot::Element(run)
            }
            Spot::Memory(address) if whole.held.language_name() == Some("Array") => {
                let array = self.types.layout(whole.held, span)?;
                let element = self.types.layout(held, span)?;
                let capacity = self.types.capacity(whole.held, span)?;
                self.require_element(
                    number,
                    (capacity, "fixed-array index is outside the declared capacity"),
                    written,
                )?;
                Spot::Memory(self.nth(*address, (array, element, capacity), number, span))
            }
            _ => {
                let buffer = self.word_at(whole, span)?;
                let number = self.converted(number, STATUS, span);
                Spot::Byte(BufferByte { buffer, number, written })
            }
        };
        let stored = self.types.stored_in_slot(held, span)?;
        let spot = if stored == Stored::Nothing { Spot::Nothing } else { spot };
        Ok(Found { spot, stored, held })
    }

    /// The value itself, where `found` holds the address of what it observes or is lent.
    /// REQ-CG-0043
    pub(super) fn reached(
        &mut self,
        found: Found,
        span: SourceSpan,
    ) -> Result<Found, BackendContractError> {
        let Stored::View(viewed) = found.stored else { return Ok(found) };
        let base = self.word_at(&found, span)?;
        let (stored, layout) = match viewed {
            Viewed::Word(ty, layout) => (Stored::Word(ty), layout),
            Viewed::Bytes(layout) => (Stored::Bytes(layout), layout),
            Viewed::Buffer => {
                let stored = Stored::Word(BackendValueType::Pointer);
                return Ok(Found { spot: Spot::Buffer(base), stored, held: found.held.owned() });
            }
        };
        Ok(Found {
            spot: Spot::Memory(Address::of(base, layout)),
            stored,
            held: found.held.owned(),
        })
    }

    /// The field `name` of the struct or the pack at `whole`, whose type is `owner`.
    /// REQ-CG-0070, REQ-CG-0076
    fn field(
        &mut self,
        whole: &Found,
        (owner, name): (&TypeName, &str),
        span: SourceSpan,
    ) -> Result<Spot, BackendContractError> {
        let Spot::Memory(address) = whole.spot else {
            return Err(unsupported(span, "internal error: a field of a word"));
        };
        if let Some(field) = self.types.layouts.packed_field_for(owner, name) {
            let base = self.pointer(address, span);
            if field.ty.name != "Array" {
                return Ok(Spot::Bits(PackedNumber { base, field, span }));
            }
            let place = self.types.layouts.field_for(owner, name);
            let place = place.and_then(|place| address.part(place.offset, place.layout));
            let elements = PackedElements::of(self.types, (base, field), place, span)?;
            return Ok(Spot::Elements(elements));
        }
        let field = self.types.layouts.field_for(owner, name);
        let field = field.and_then(|field| address.part(field.offset, field.layout));
        let field = field
            // The storage of a pack begins where the pack does.
            .or_else(|| self.types.layouts.is_pack(owner).then_some(address))
            .ok_or_else(|| unsupported(span, "internal error: a field without a place"))?;
        Ok(Spot::Memory(field))
    }

    /// The payload slot `slot` of the variant `variant` of the enum at `whole`. The address that an
    /// `Option` of one is, is the payload itself.
    /// REQ-CG-0032
    fn payload(
        &mut self,
        whole: Found,
        (variant, slot): (usize, usize),
        held: HeldType,
        span: SourceSpan,
    ) -> Result<Found, BackendContractError> {
        let stored = self.types.stored_in_slot(held, span)?;
        let layout = self.enum_layout(&whole, span)?;
        let found = |spot| Ok(Found { spot, stored, held });
        if stored == Stored::Nothing {
            return found(Spot::Nothing);
        }
        if layout.niche_pointer {
            if let Spot::Memory(address) = whole.spot {
                return found(Spot::Memory(address));
            }
            let (subject, payload_type) =
                (self.word_at(&whole, span)?, required_word(stored, span)?);
            let payload = self.made(payload_type, |result| BackendInstruction::EnumPayload {
                result,
                subject,
                layout,
                payload_type,
                span,
            });
            return found(Spot::Word(payload));
        }
        let owner = self.types.named(whole.held.owned(), span);
        let name = self.types.declarations.variant_name(whole.held.ty, variant);
        let fields =
            name.and_then(|name| self.types.layouts.enum_variant_payload_fields(&owner, name));
        let field = fields.as_ref().and_then(|fields| fields.get(slot));
        let place = field.zip(match whole.spot {
            Spot::Memory(address) => Some(address),
            _ => None,
        });
        let place = place.and_then(|(field, address)| {
            address.part(layout.payload_offset + field.offset, field.layout)
        });
        let place =
            place.ok_or_else(|| unsupported(span, "internal error: a payload without a place"))?;
        found(Spot::Memory(place))
    }

    pub(super) fn enum_layout(
        &self,
        whole: &Found,
        span: SourceSpan,
    ) -> Result<BackendEnumLayout, BackendContractError> {
        let layout =
            self.types.layouts.enum_layout_for(&self.types.named(whole.held.owned(), span));
        layout.ok_or_else(|| unsupported(span, "internal error: an enum without a layout"))
    }

    /// The program stops where `index` is the number of no element.
    fn require_element(
        &mut self,
        index: BackendValueId,
        (capacity, reason): (u32, &str),
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let BackendValueType::Integer { signed, .. } = self.values.ty(index) else {
            return Err(unsupported(span, "array index must be an integer"));
        };
        let reason = reason.to_owned();
        self.instructions.push(BackendInstruction::TrapIfArrayIndexOutOfBounds {
            index,
            signed,
            capacity,
            reason,
            span,
        });
        Ok(())
    }

    fn nth(
        &mut self,
        array: Address,
        (aggregate_layout, element_layout, capacity): (BackendLayout, BackendLayout, u32),
        index: BackendValueId,
        span: SourceSpan,
    ) -> Address {
        let base = self.pointer(array, span);
        let element =
            self.made(BackendValueType::Pointer, |result| BackendInstruction::ArrayElementLoad {
                result,
                base,
                index,
                aggregate_layout,
                element_layout,
                element_type: BackendValueType::Aggregate { layout: element_layout },
                capacity,
                big_endian: false,
                span,
            });
        let alignment = element_layout.alignment.min(array.alignment());
        Address::of(element, BackendLayout { alignment, ..element_layout })
    }
}
