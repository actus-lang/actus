//! Values of several parts: a struct, a pack, a variant of an enum, and the choice by a variant.

use crate::ast::{HeldType, Holding, TypeId};
use crate::codegen::{
    BackendContractError, BackendEnumLayout, BackendInstruction, BackendIntegerCompareOp,
    BackendLayout, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::{BlockId, Operand, Part, Place, Projection, TagArm};

use super::super::errors::unsupported;
use super::blocks::{BodyLowering, backend_id};
use super::homes::Stored;
use super::memory::Address;
use super::places::{Found, Spot};
use super::transfers::Made;
use super::writer::FunctionWriter;

/// A part of a new value: the slot that it goes to, and what goes there.
pub(super) type NewPart<'o> = (Projection, &'o Operand);

/// What each part of a new value is, before the value has a place.
type ReadyParts = Vec<(Projection, Made)>;

impl BodyLowering<'_> {
    /// Puts a struct or a pack of the type `ty` at `target`.
    /// REQ-CG-0121
    pub(super) fn structure(
        &mut self,
        target: &Place,
        (ty, fields): (TypeId, &[(String, Operand)]),
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let parts = fields.iter().map(|(name, operand)| {
            let held = self.writer.types.declarations.field(ty, name);
            let held =
                held.ok_or_else(|| unsupported(span, "internal error: a field without a type"))?;
            Ok((Projection { part: Part::Field { name: name.clone() }, held }, operand))
        });
        let parts = parts.collect::<Result<Vec<_>, _>>()?;
        self.composed(target, (ty, None), parts, span)
    }

    /// Puts the variant `variant` of the enum `ty` at `target`.
    /// REQ-CG-0032, REQ-CG-0121
    pub(super) fn variant(
        &mut self,
        target: &Place,
        (ty, variant): (TypeId, usize),
        slots: &[(usize, Operand)],
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let parts = slots.iter().map(|(slot, operand)| {
            let held = self.writer.types.declarations.payload(ty, variant, *slot);
            let held =
                held.ok_or_else(|| unsupported(span, "internal error: a payload without a type"))?;
            Ok((Projection { part: Part::Payload { variant, slot: *slot }, held }, operand))
        });
        let parts = parts.collect::<Result<Vec<_>, _>>()?;
        let owned = HeldType { ty, holding: Holding::Owned };
        let Stored::Word(word) = self.writer.types.stored(owned, span)? else {
            return self.composed(target, (ty, Some(variant)), parts, span);
        };
        let value = self.variant_word((owned, variant), word, &parts, span)?;
        let found = self.find(target, span)?;
        self.writer.put(found, Made::Word(value), span)
    }

    /// The word that a variant is: the tag of an enum without payloads, or the address that an
    /// `Option` of one holds.
    /// REQ-CG-0032, REQ-CG-0069
    pub(super) fn variant_word(
        &mut self,
        (owned, variant): (HeldType, usize),
        word: BackendValueType,
        parts: &[NewPart<'_>],
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let tag = self.writer.tag(owned, variant, span)?;
        if matches!(word, BackendValueType::Integer { .. }) {
            return Ok(self.writer.tag_value(word, tag, span));
        }
        let layout =
            self.writer.types.layouts.enum_layout_for(&self.writer.types.named(owned, span));
        let layout =
            layout.ok_or_else(|| unsupported(span, "internal error: an enum without a layout"))?;
        let payload = parts.first().map(|(slot, operand)| self.part_word(slot, operand, span));
        let payload = payload.transpose()?;
        let payload_type = payload.map(|payload| self.writer.values.ty(payload));
        Ok(self.writer.made(word, |result| BackendInstruction::EnumConstruct {
            result,
            discriminant: tag,
            payload,
            layout,
            payload_type,
            span,
        }))
    }

    /// The word that goes to `slot`: the one that `operand` is, or the address of it.
    fn part_word(
        &mut self,
        slot: &Projection,
        operand: &Operand,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        match self.writer.types.stored_in_slot(slot.held, span)? {
            Stored::View(_) => self.reference(operand, span),
            _ => self.operand(operand, span),
        }
    }

    /// What `operand` is for `slot` of a new value.
    pub(super) fn part_of_value(
        &mut self,
        slot: &Projection,
        operand: &Operand,
        span: SourceSpan,
    ) -> Result<Made, BackendContractError> {
        match self.writer.types.stored_in_slot(slot.held, span)? {
            Stored::View(_) => self.reference(operand, span).map(Made::Word),
            _ => self.participant(operand, span),
        }
    }

    /// Puts a value of the type `ty` with `parts` at `target`. The parts are ready before the
    /// place gets any of them, so the new value can take parts of the one that it replaces.
    /// REQ-CG-0121, REQ-CG-0123
    fn composed(
        &mut self,
        target: &Place,
        (ty, variant): (TypeId, Option<usize>),
        parts: Vec<NewPart<'_>>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let takes_from_target = |(_, operand): &NewPart<'_>| {
            operand.place().is_some_and(|place| place.local == target.local)
        };
        let mut replaces_itself = false;
        let (mut ready, mut left) = (Vec::new(), Vec::new());
        for part in parts {
            let takes = takes_from_target(&part);
            let (slot, operand) = part;
            let made = self.part_of_value(&slot, operand, span)?;
            replaces_itself |= takes && matches!(made, Made::Bytes(_) | Made::Elements(_));
            left.extend(self.left_by(operand, &made));
            ready.push((slot, made));
        }
        let found = self.find(target, span)?;
        let found = self.writer.reached(found, span)?;
        let (Spot::Memory(place), Stored::Bytes(layout)) = (&found.spot, found.stored) else {
            return Err(unsupported(span, "internal error: a value of parts without a place"));
        };
        let owned = HeldType { ty, holding: Holding::Owned };
        if !replaces_itself {
            self.writer.filled((owned, variant), (*place, layout), ready, span)?;
            return self.all_vacated(left, span);
        }
        let beside = self.writer.beside(layout, self.writer.ends.holds_secret(owned), span)?;
        self.writer.filled((owned, variant), (beside.place, layout), ready, span)?;
        self.all_vacated(left, span)?;
        self.writer.copy(*place, beside.place, span)?;
        self.writer.leave(beside, span)
    }

    /// Every value of `left` has gone to another place.
    /// REQ-CLEAN-0108
    pub(super) fn all_vacated(
        &mut self,
        left: Vec<(HeldType, Address)>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        left.into_iter().try_for_each(|(held, place)| self.writer.vacated(held, place, span))
    }

    /// Goes on in the block of the variant that the enum at `subject` holds. Where the arms name
    /// every variant, the last one needs no question.
    pub(super) fn choice_by_variant(
        &mut self,
        subject: &Place,
        (arms, otherwise): (&[TagArm], Option<BlockId>),
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let found = self.find(subject, span)?;
        let found = self.writer.reached(found, span)?;
        let owned = found.held.owned();
        let (arms, last) = match (otherwise, arms.split_last()) {
            (Some(otherwise), _) => (arms, otherwise),
            (None, Some((last, arms))) => (arms, last.block),
            (None, None) => {
                return Err(unsupported(span, "internal error: a choice without an arm"));
            }
        };
        if arms.is_empty() {
            return self.go_to(last, span);
        }
        let held = self.writer.tag_at(found, span)?;
        let ty = self.writer.values.ty(held);
        for (place, arm) in arms.iter().enumerate() {
            let tag = self.writer.tag(owned, arm.variant, span)?;
            let tag = self.writer.tag_value(ty, tag, span);
            let is_held = self.writer.made(BackendValueType::Bool, |result| {
                BackendInstruction::IntegerCompare {
                    result,
                    operation: BackendIntegerCompareOp::Equals,
                    left: held,
                    right: tag,
                    signed: false,
                    span,
                }
            });
            let then = (backend_id(arm.block), self.way(arm.block, span)?);
            if place + 1 == arms.len() {
                let other = (backend_id(last), self.way(last, span)?);
                self.writer.branch(is_held, then, other, span);
            } else {
                let next = self.writer.new_block();
                self.writer.branch(is_held, then, (next, Vec::new()), span);
                self.writer.begin(next, &[], span);
            }
        }
        Ok(())
    }
}

impl FunctionWriter<'_> {
    /// Writes `parts`, and the tag of `variant`, at `place`. No byte of a new value stays as it
    /// was there before, so bytes that no part covers are zero.
    /// REQ-CG-0030, REQ-CG-0123
    fn filled(
        &mut self,
        (owned, variant): (HeldType, Option<usize>),
        (place, layout): (Address, BackendLayout),
        parts: ReadyParts,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let mut covered = 0;
        for (slot, _) in &parts {
            let is_pack_field = self.types.is_pack_field(owned, &slot.part, span);
            covered += if is_pack_field { 0 } else { self.types.layout(slot.held, span)?.size };
        }
        let whole =
            || Found { spot: Spot::Memory(place), stored: Stored::Bytes(layout), held: owned };
        let tag_layout = match variant {
            Some(_) => Some(self.enum_layout(&whole(), span)?),
            None => None,
        };
        covered += tag_layout.map_or(0, |layout| u32::from(layout.discriminant_size));
        if covered < layout.size {
            self.zero(place, span);
        }
        if let Some((variant, layout)) = variant.zip(tag_layout) {
            self.put_tag((owned, variant), (place, layout), span)?;
        }
        for (slot, made) in parts {
            let found = self.part(whole(), &slot, span)?;
            self.put_part(found, made, span)?;
        }
        Ok(())
    }

    /// Writes the tag of `variant` into the enum of the type `owned` at `place`.
    /// REQ-CG-0032
    pub(super) fn put_tag(
        &mut self,
        (owned, variant): (HeldType, usize),
        (place, layout): (Address, BackendEnumLayout),
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let size = layout.discriminant_size;
        let ty = BackendValueType::Integer { signed: false, width: size * 8 };
        let tag = self.tag(owned, variant, span)?;
        let tag = self.tag_value(ty, tag, span);
        let access = BackendLayout { size: size.into(), alignment: size.into() };
        let place = place.part(layout.discriminant_offset, access);
        let place =
            place.ok_or_else(|| unsupported(span, "internal error: a tag without a place"))?;
        self.store(place, (tag, access), span);
        Ok(())
    }

    /// Writes the part `made` of a new value into its slot at `found`. A slot that observes a
    /// value holds the address of it.
    pub(super) fn put_part(
        &mut self,
        found: Found,
        made: Made,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        match (made, found.stored) {
            (Made::Word(address), Stored::View(_)) => self.put_word(&found, address, span),
            (made, _) => self.put(found, made, span),
        }
    }

    /// The tag of the variant `variant` of the enum `owned`.
    /// REQ-CG-0033
    pub(super) fn tag(
        &self,
        owned: HeldType,
        variant: usize,
        span: SourceSpan,
    ) -> Result<u32, BackendContractError> {
        let name = self.types.declarations.variant_name(owned.ty, variant);
        let owner = self.types.named(owned, span);
        let tag = name.and_then(|name| self.types.layouts.enum_variant(&owner, name));
        tag.map(|(tag, _)| tag)
            .ok_or_else(|| unsupported(span, "internal error: a variant without a tag"))
    }

    pub(super) fn tag_value(
        &mut self,
        ty: BackendValueType,
        tag: u32,
        span: SourceSpan,
    ) -> BackendValueId {
        let value = u64::from(tag);
        self.made(ty, |result| BackendInstruction::Constant { result, ty, value, span })
    }

    /// The tag of the variant that the enum at `found` holds.
    pub(super) fn tag_at(
        &mut self,
        found: Found,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        if matches!(found.stored, Stored::Word(BackendValueType::Integer { .. })) {
            return self.word_at(&found, span);
        }
        let layout = self.enum_layout(&found, span)?;
        let size = layout.discriminant_size;
        let ty = BackendValueType::Integer { signed: false, width: size * 8 };
        if matches!(found.stored, Stored::Word(_)) {
            let subject = self.word_at(&found, span)?;
            return Ok(self.made(ty, |result| BackendInstruction::EnumDiscriminant {
                result,
                subject,
                layout,
                span,
            }));
        }
        let access = BackendLayout { size: size.into(), alignment: size.into() };
        let place = match found.spot {
            Spot::Memory(address) => address.part(layout.discriminant_offset, access),
            _ => None,
        };
        let place =
            place.ok_or_else(|| unsupported(span, "internal error: a tag without a place"))?;
        Ok(self.load(place, (ty, access), span))
    }
}
