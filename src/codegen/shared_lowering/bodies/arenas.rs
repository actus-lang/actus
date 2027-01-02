//! Arenas: storage in the frame that values are placed in, one behind the other.

use crate::ast::{HeldType, Holding};
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendIntegerBinaryOp, BackendIntegerCompareOp,
    BackendLayout, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::{Argument, Place};

use super::super::errors::unsupported;
use super::blocks::BodyLowering;
use super::homes::Home;
use super::memory::Address;
use super::transfers::Made;
use super::writer::FunctionWriter;

/// The type of the number of bytes that an arena has given away.
const COUNT: BackendValueType = BackendValueType::Integer { signed: false, width: 32 };
const COUNT_LAYOUT: BackendLayout = BackendLayout { size: 4, alignment: 4 };

/// What the storage of an arena is aligned for: no type of the language needs more.
const ALIGNMENT: u32 = 16;

/// An arena: `capacity` bytes, and behind them the number of those that are given away.
/// REQ-CG-0124
struct Arena {
    storage: Address,
    capacity: u32,
    count: Address,
}

impl BodyLowering<'_> {
    /// Puts a new arena, which is empty, at `result`.
    /// REQ-CG-0124, REQ-OWN-0102
    pub(super) fn new_arena(
        &mut self,
        result: Option<&Place>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let Some(result) = result else { return Ok(()) };
        let found = self.find(result, span)?;
        let (_, layout) = self.writer.arena_layout(found.held, span)?;
        let storage = self.writer.frame_slot(layout, span);
        let arena = self.writer.pointer(storage, span);
        self.writer.empty_arena((arena, found.held), span)?;
        self.writer.put_word(&found, arena, span)
    }

    /// Empties the arena that is lent, and its storage stays.
    /// REQ-CLEAN-0068
    pub(super) fn emptied_arena(
        &mut self,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let [arena] = arguments else {
            return Err(unsupported(span, "internal error: an arena that is not named"));
        };
        let lent = self.operand(&arena.operand, span)?;
        self.writer.empty_arena((lent, owned(arena)), span)
    }

    /// Places a value in an arena. The value at `result` is the one in the arena. A word is the
    /// value itself wherever it lies.
    /// REQ-CG-0124, REQ-OWN-0081, REQ-OWN-0098
    pub(super) fn placed(
        &mut self,
        arguments: &[Argument],
        result: Option<&Place>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let [arena, value] = arguments else {
            return Err(unsupported(span, "place requires an arena and a value"));
        };
        let lent = self.operand(&arena.operand, span)?;
        let made = self.participant(&value.operand, span)?;
        let left = self.left_by(&value.operand, &made);
        let layout = self.writer.types.layout(owned(value), span)?;
        let room = self.writer.room_in_arena((lent, owned(arena)), layout, span)?;
        let placed = match made {
            Made::Bytes(source) => {
                self.writer.copy(room, source, span)?;
                Made::Bytes(room)
            }
            Made::Word(word) => {
                self.writer.store(room, (word, layout), span);
                Made::Word(word)
            }
            made => made,
        };
        if let Some((held, place)) = left {
            self.writer.vacated(held, place, span)?;
        }
        let Some(result) = result else { return Ok(()) };
        if let (Made::Bytes(room), true, Some(Home::Arena(_))) =
            (&placed, result.path.is_empty(), self.homes.get(result.local.0))
        {
            let address = self.writer.pointer(*room, span);
            self.writer.held.insert(result.local, address);
            return Ok(());
        }
        let found = self.find(result, span)?;
        self.writer.put(found, placed, span)?;
        self.writer.vacated(owned(value), room, span)
    }
}

/// The type of the participant that `argument` is.
fn owned(argument: &Argument) -> HeldType {
    HeldType { ty: argument.parameter.ty, holding: Holding::Owned }
}

impl FunctionWriter<'_> {
    /// The capacity of an arena of the type `held`, and the layout of its storage.
    fn arena_layout(
        &self,
        held: HeldType,
        span: SourceSpan,
    ) -> Result<(u32, BackendLayout), BackendContractError> {
        let name = self.types.named(held.owned(), span);
        let capacity = name.arguments.first().and_then(|capacity| capacity.name.parse().ok());
        let capacity: u32 = capacity
            .filter(|capacity| *capacity > 0)
            .ok_or_else(|| unsupported(span, "arena capacity is not concrete"))?;
        let size = capacity.checked_add(COUNT_LAYOUT.size);
        let size = size.and_then(|size| size.checked_next_multiple_of(ALIGNMENT));
        let size = size.ok_or_else(|| unsupported(span, "arena capacity exceeds the frame"))?;
        Ok((capacity, BackendLayout { size, alignment: ALIGNMENT }))
    }

    /// The arena of the type `held` whose storage is at `address`.
    fn arena(
        &self,
        (address, held): (BackendValueId, HeldType),
        span: SourceSpan,
    ) -> Result<Arena, BackendContractError> {
        let (capacity, layout) = self.arena_layout(held, span)?;
        let storage = Address::of(address, layout);
        let count = storage.part(layout.size - COUNT_LAYOUT.size, COUNT_LAYOUT);
        let count = count.ok_or_else(|| unsupported(span, "internal error: an arena"))?;
        Ok(Arena { storage, capacity, count })
    }

    fn empty_arena(
        &mut self,
        arena: (BackendValueId, HeldType),
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let arena = self.arena(arena, span)?;
        let nothing = self.count(0, span);
        self.store(arena.count, (nothing, COUNT_LAYOUT), span);
        Ok(())
    }

    /// The next bytes of `arena` for a value of `layout`, which are given away from now on. The
    /// program stops when there are not that many.
    /// REQ-CG-0124
    fn room_in_arena(
        &mut self,
        arena: (BackendValueId, HeldType),
        layout: BackendLayout,
        span: SourceSpan,
    ) -> Result<Address, BackendContractError> {
        let arena = self.arena(arena, span)?;
        if layout.alignment > ALIGNMENT {
            return Err(unsupported(span, "internal error: a value of a larger alignment"));
        }
        let given = self.load(arena.count, (COUNT, COUNT_LAYOUT), span);
        let start = match layout.alignment {
            0 | 1 => given,
            alignment => {
                let wider = self.counted(BackendIntegerBinaryOp::Add, given, alignment - 1, span);
                self.counted(BackendIntegerBinaryOp::BitwiseAnd, wider, !(alignment - 1), span)
            }
        };
        self.require_room(start, arena.capacity.checked_sub(layout.size), span);
        let end = self.counted(BackendIntegerBinaryOp::Add, start, layout.size, span);
        self.store(arena.count, (end, COUNT_LAYOUT), span);
        let base = self.pointer(arena.storage, span);
        let byte = BackendLayout { size: 1, alignment: 1 };
        let extent = BackendLayout { size: arena.capacity, alignment: 1 };
        let room =
            self.made(BackendValueType::Pointer, |result| BackendInstruction::ArrayElementLoad {
                result,
                base,
                index: start,
                aggregate_layout: extent,
                element_layout: byte,
                element_type: BackendValueType::Aggregate { layout: byte },
                capacity: arena.capacity,
                big_endian: false,
                span,
            });
        Ok(Address::of(room, layout))
    }

    /// Goes on where a value that begins at `start` fits, as it does up to the byte `last`. There
    /// is no such byte where the value is larger than the arena.
    fn require_room(&mut self, start: BackendValueId, last: Option<u32>, span: SourceSpan) {
        let (full, fits) = (self.new_block(), self.new_block());
        let (is_over, bound) = match last {
            Some(last) => (BackendIntegerCompareOp::GreaterThan, last),
            None => (BackendIntegerCompareOp::GreaterEquals, 0),
        };
        let bound = self.count(bound, span);
        let is_over = self.compared(is_over, (start, bound), span);
        self.branch(is_over, (full, Vec::new()), (fits, Vec::new()), span);
        self.begin(full, &[], span);
        let reason = "arena capacity exceeded".to_owned();
        self.instructions.push(BackendInstruction::Trap { reason, span });
        self.begin(fits, &[], span);
    }

    fn count(&mut self, number: u32, span: SourceSpan) -> BackendValueId {
        let value = u64::from(number);
        self.made(COUNT, |result| BackendInstruction::Constant { result, ty: COUNT, value, span })
    }

    /// `operation` of `left` and `right`, which no program brings out of the range of a
    /// [`COUNT`]: the storage of an arena is larger than any of the numbers.
    fn counted(
        &mut self,
        operation: BackendIntegerBinaryOp,
        left: BackendValueId,
        right: u32,
        span: SourceSpan,
    ) -> BackendValueId {
        let right = self.count(right, span);
        self.made(COUNT, |result| BackendInstruction::IntegerBinary {
            result,
            operation,
            left,
            right,
            ty: COUNT,
            span,
        })
    }
}
