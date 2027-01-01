//! A value that is built in a block of its own, and the box that owns it.

use crate::ast::{HeldType, Holding};
use crate::codegen::abi::RESULT_OK;
use crate::codegen::{
    BackendContractError, BackendIntegerCompareOp, BackendLayout, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::{BlockId, BuiltValue, Part, Place, Projection};
use crate::runtime::BOXED_ALLOCATE_SYMBOL;

use super::super::errors::unsupported;
use super::blocks::{BodyLowering, backend_id};
use super::building::NewPart;
use super::homes::Stored;
use super::memory::Address;
use super::places::{Found, Spot};
use super::storage::ResultPlace;
use super::transfers::Made;
use super::writer::FunctionWriter;

/// A value whose parts are ready, before it has a place.
enum Ready {
    Made(Made),
    /// A value of the type `held`, or the variant `variant` of it, with its parts.
    Parts {
        held: HeldType,
        variant: Option<usize>,
        parts: Vec<(Projection, Ready)>,
    },
    /// Every byte is zero.
    Zeroes,
}

/// The places that the parts of a value leave.
type Left = Vec<(HeldType, Address)>;

impl BodyLowering<'_> {
    /// Builds `value` in a block of its own, and puts the box at `result`. Every part is ready
    /// before the runtime is asked for the block. Without one, `result` holds the error and no
    /// part has left its place.
    /// REQ-STD-0018, REQ-STD-0019, REQ-STD-0022
    pub(super) fn boxed(
        &mut self,
        (contents, value): (HeldType, &BuiltValue),
        result: &Place,
        (built, refused): (BlockId, BlockId),
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let mut left = Left::new();
        let ready = self.ready(contents, value, &mut left, span)?;
        let layout = self.writer.types.layout(contents, span)?;
        let found = self.block_for(value, layout, result, span)?;
        let tag = self.writer.tag_at(found.clone(), span)?;
        let wanted = self.writer.tag_value(self.writer.values.ty(tag), RESULT_OK, span);
        let is_there = self.writer.compared(BackendIntegerCompareOp::Equals, (tag, wanted), span);
        let (next, other) =
            (self.writer.new_block(), (backend_id(refused), self.way(refused, span)?));
        self.writer.branch(is_there, (next, Vec::new()), other, span);
        self.writer.begin(next, &[], span);
        let variant = self.writer.types.declarations.variant(found.held.ty, "Ok");
        let variant =
            variant.ok_or_else(|| unsupported(span, "internal error: a box without a result"))?;
        let owner = self.writer.types.declarations.payload(found.held.ty, variant, 0);
        let held =
            owner.ok_or_else(|| unsupported(span, "internal error: a result without a box"))?;
        let slot = Projection { part: Part::Payload { variant, slot: 0 }, held };
        let owner = self.writer.part(found, &slot, span)?;
        let inside = self.writer.contents_of(&owner, span)?;
        let inside = self.writer.part(owner, &inside, span)?;
        self.writer.built(inside, ready, span)?;
        self.all_vacated(left, span)?;
        self.go_to(built, span)
    }

    /// Asks the runtime for a zeroed block for a value of `layout`, and puts what it answers at
    /// `result`.
    /// REQ-STD-0018
    fn block_for(
        &mut self,
        value: &BuiltValue,
        layout: BackendLayout,
        result: &Place,
        span: SourceSpan,
    ) -> Result<Found, BackendContractError> {
        let found = self.find(result, span)?;
        let Stored::Bytes(answer) = found.stored else {
            return Err(unsupported(span, "internal error: a result that is a word"));
        };
        let place = self.place_of_result(Some(result), &value.operands(), answer, span)?;
        let mut arguments = vec![self.writer.pointer(place.address(), span)];
        arguments
            .extend([layout.size, layout.alignment].map(|number| self.writer.size(number, span)));
        self.writer.runtime_action(BOXED_ALLOCATE_SYMBOL, arguments, span)?;
        if let ResultPlace::Beside(beside) = place {
            self.writer.put(found.clone(), Made::Bytes(beside.place), span)?;
            self.writer.leave(beside, span)?;
        }
        self.writer.reached(found, span)
    }

    /// Makes the parts of `value`, which goes to a slot that holds `slot`, ready in the order in
    /// which they are written.
    /// REQ-CG-0106
    fn ready(
        &mut self,
        slot: HeldType,
        value: &BuiltValue,
        left: &mut Left,
        span: SourceSpan,
    ) -> Result<Ready, BackendContractError> {
        let types = self.writer.types;
        let missing = || unsupported(span, "internal error: a slot without a type");
        let (ty, variant, given) = match value {
            BuiltValue::Zeroes { .. } => return Ok(Ready::Zeroes),
            BuiltValue::Part(operand) => {
                // The place of the part does not matter, only what it holds.
                let slot = Projection { part: Part::Contents, held: slot };
                let made = self.part_of_value(&slot, operand, span)?;
                left.extend(self.left_by(operand, &made));
                return Ok(Ready::Made(made));
            }
            BuiltValue::Struct { ty, fields } => {
                let fields = fields.iter().map(|(name, part)| {
                    let held = types.declarations.field(*ty, name).ok_or_else(missing)?;
                    Ok((Projection { part: Part::Field { name: name.clone() }, held }, part))
                });
                (*ty, None, fields.collect::<Result<Vec<_>, BackendContractError>>()?)
            }
            BuiltValue::Variant { ty, variant, slots } => {
                let slots = slots.iter().map(|(slot, part)| {
                    let held = types.declarations.payload(*ty, *variant, *slot);
                    let part_of = Part::Payload { variant: *variant, slot: *slot };
                    Ok((Projection { part: part_of, held: held.ok_or_else(missing)? }, part))
                });
                (*ty, Some(*variant), slots.collect::<Result<Vec<_>, BackendContractError>>()?)
            }
        };
        let held = HeldType { ty, holding: Holding::Owned };
        if let (Some(variant), Stored::Word(word)) = (variant, types.stored(held, span)?) {
            return self.ready_word((held, variant), word, &given, span);
        }
        let parts = given.into_iter().map(|(slot, part)| {
            let ready = self.ready(slot.held, part, left, span)?;
            Ok((slot, ready))
        });
        Ok(Ready::Parts { held, variant, parts: parts.collect::<Result<_, _>>()? })
    }

    /// The variant of an enum whose value is one word. Its payload, if it has one, is a part that
    /// is ready.
    /// REQ-CG-0069
    fn ready_word(
        &mut self,
        named: (HeldType, usize),
        word: BackendValueType,
        given: &[(Projection, &BuiltValue)],
        span: SourceSpan,
    ) -> Result<Ready, BackendContractError> {
        let parts = given.iter().map(|(slot, part)| match part {
            BuiltValue::Part(operand) => Ok((slot.clone(), operand)),
            _ => Err(unsupported(span, "internal error: a word of several parts")),
        });
        let parts = parts.collect::<Result<Vec<NewPart<'_>>, _>>()?;
        let value = self.variant_word(named, word, &parts, span)?;
        Ok(Ready::Made(Made::Word(value)))
    }
}

impl FunctionWriter<'_> {
    /// Writes `ready` at `found`, a place whose bytes are all zero.
    /// REQ-STD-0019, REQ-CG-0123
    fn built(
        &mut self,
        found: Found,
        ready: Ready,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let (held, variant, parts) = match ready {
            Ready::Zeroes => return Ok(()),
            Ready::Made(made) => return self.put_part(found, made, span),
            Ready::Parts { held, variant, parts } => (held, variant, parts),
        };
        if let Some(variant) = variant {
            let layout = self.enum_layout(&found, span)?;
            let Spot::Memory(place) = &found.spot else {
                return Err(unsupported(span, "internal error: an enum without a place"));
            };
            self.put_tag((held, variant), (*place, layout), span)?;
        }
        for (slot, part) in parts {
            let place = self.part(found.clone(), &slot, span)?;
            self.built(place, part, span)?;
        }
        Ok(())
    }

    /// A number of bytes as the allocator takes it, which is the same on every target.
    /// REQ-FFI-0001
    fn size(&mut self, number: u32, span: SourceSpan) -> BackendValueId {
        self.tag_value(BackendValueType::Integer { signed: false, width: 64 }, number, span)
    }
}
