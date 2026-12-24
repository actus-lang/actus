//! The access of a run of bits in the storage of a pack, by the bytes that hold it.

use super::super::SharedExpressionProvider;
use super::super::literals::integer_constant;
use crate::codegen::BackendExpressionProvider;
use crate::codegen::contract::LiteralNumber;
use crate::codegen::{
    BackendInstruction, BackendIntegerBinaryOp as Operation, BackendLayout, BackendValueId,
    BackendValueType,
};
use crate::lexer::SourceSpan;

/// The number of type `ty` in `width` bits of the storage of a pack at `base`.
///
/// The storage is one number: its byte `n` is at the address `n` in `layout little` and at the
/// other end, `size - 1 - n`, in `layout big`. A run is read and written by the bytes that hold
/// it, so its place needs no alignment, and a write changes no bit beside it.
/// REQ-CG-0075
#[derive(Clone, Copy)]
pub(in crate::codegen::shared_lowering::expression) struct BitRun {
    pub(super) base: BackendValueId,
    pub(super) storage: BackendLayout,
    pub(super) big_endian: bool,
    pub(super) position: Position,
    pub(super) width: u8,
    pub(super) ty: BackendValueType,
    pub(super) span: SourceSpan,
}

/// The place of the lowest bit of a run in the number that the storage is.
#[derive(Clone, Copy)]
pub(super) enum Position {
    Known(u32),
    /// A `u32` that the program computes, and its remainder by 8 when every element has the same.
    Computed(BackendValueId, Option<u32>),
}

impl BitRun {
    pub(in crate::codegen::shared_lowering::expression) fn ty(&self) -> BackendValueType {
        self.ty
    }

    /// The number that the bits are.
    pub(in crate::codegen::shared_lowering::expression) fn read(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BackendValueId {
        let (unit, count) = self.units();
        let mut steps = Steps { provider, instructions, span: self.span, ty: self.carrier() };
        if (unit, count) == (u32::from(self.width), 1) {
            return steps.load(self, 0, unit, self.ty);
        }
        let word = BackendValueType::Integer { signed: false, width: unit as u8 };
        let units = (0..count).map(|unit_index| {
            let loaded = steps.load(self, unit_index, unit, word);
            steps.cast(loaded, word, steps.ty)
        });
        let units = units.collect::<Vec<_>>();
        let joined = match self.position.shift() {
            Some(0) => steps.join(&units, unit),
            shift => {
                let (count, rest) = steps.shift_counts(self.position, shift);
                let low = steps.binary(Operation::ShiftRight, units[0], count);
                let high = steps.join(&units[1..], unit);
                let high = steps.binary(Operation::ShiftLeft, high, rest);
                steps.binary(Operation::BitwiseOr, low, high)
            }
        };
        // The bits above the run are left out, and its highest bit is the sign.
        let spare = steps.count(steps.width() - u32::from(self.width));
        let raised = steps.binary(Operation::ShiftLeft, joined, spare);
        let number = steps.binary(Operation::ShiftRight, raised, spare);
        steps.cast(number, steps.ty, self.ty)
    }

    /// Writes `value`, a number of the type of the run, into the bits.
    pub(in crate::codegen::shared_lowering::expression) fn write(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        value: BackendValueId,
        instructions: &mut Vec<BackendInstruction>,
    ) {
        let (unit, count) = self.units();
        let mut steps = Steps { provider, instructions, span: self.span, ty: self.carrier() };
        if (unit, count) == (u32::from(self.width), 1) {
            return steps.store(self, 0, value, self.ty);
        }
        let word = BackendValueType::Integer { signed: false, width: unit as u8 };
        let value = steps.cast(value, self.ty, steps.ty);
        let whole = steps.number(u128::MAX >> (128 - unit));
        for index in 0..count {
            let bits = steps.unit_of(self.position, value, index, unit);
            let bits = steps.binary(Operation::BitwiseAnd, bits, whole);
            let bits = match self.mask(index, unit) {
                Mask::Whole => bits,
                Mask::Known(mask) => {
                    let mask = steps.number(mask);
                    steps.merge(self, index, bits, (mask, whole))
                }
                Mask::Computed => {
                    let run = steps.number(u128::MAX >> (128 - u32::from(self.width)));
                    let mask = steps.unit_of(self.position, run, index, unit);
                    let mask = steps.binary(Operation::BitwiseAnd, mask, whole);
                    steps.merge(self, index, bits, (mask, whole))
                }
            };
            let bits = steps.cast(bits, steps.ty, word);
            steps.store(self, index, bits, word);
        }
    }

    /// The width of the units that the run is accessed by, and how many of them hold it: whole
    /// words when the run is whole bytes that make them up, and single bytes otherwise.
    fn units(&self) -> (u32, u32) {
        let width = u32::from(self.width);
        match (self.position.shift(), width) {
            (Some(0), 16 | 32 | 64) => (width, 1),
            (Some(0), 128) => (64, 2),
            (shift, _) => (8, (shift.unwrap_or(7) + width).div_ceil(8)),
        }
    }

    /// The type in which the bits of the run are put together: it holds a number of the run, and
    /// a shift by a whole byte stays below its width.
    fn carrier(&self) -> BackendValueType {
        let BackendValueType::Integer { signed, .. } = self.ty else { return self.ty };
        let width = self.width.next_power_of_two().max(16);
        BackendValueType::Integer { signed, width }
    }

    /// Which bits of the unit `index` belong to the run.
    fn mask(&self, index: u32, unit: u32) -> Mask {
        let Some(shift) = self.position.shift() else { return Mask::Computed };
        let run = shift..shift + u32::from(self.width);
        let bits = (0..unit).filter(|bit| run.contains(&(index * unit + bit)));
        let mask = bits.fold(0u128, |mask, bit| mask | 1 << bit);
        if mask == u128::MAX >> (128 - unit) { Mask::Whole } else { Mask::Known(mask) }
    }
}

enum Mask {
    Whole,
    Known(u128),
    Computed,
}

impl Position {
    /// The place of the lowest bit in its byte, when it is known.
    fn shift(self) -> Option<u32> {
        match self {
            Self::Known(position) => Some(position % 8),
            Self::Computed(_, shift) => shift,
        }
    }
}

/// The instructions of one access, computed at the type `ty`.
struct Steps<'a, 'b> {
    provider: &'a mut SharedExpressionProvider<'b>,
    instructions: &'a mut Vec<BackendInstruction>,
    span: SourceSpan,
    ty: BackendValueType,
}

const COUNT: BackendValueType = BackendValueType::Integer { signed: false, width: 32 };

impl Steps<'_, '_> {
    fn width(&self) -> u32 {
        match self.ty {
            BackendValueType::Integer { width, .. } => u32::from(width),
            _ => 0,
        }
    }

    /// The constant `magnitude` at the type of the access.
    fn number(&mut self, magnitude: u128) -> BackendValueId {
        let number = LiteralNumber { negative: false, magnitude };
        integer_constant(self.provider, self.ty, number, self.span, self.instructions)
    }

    fn count(&mut self, count: u32) -> BackendValueId {
        let result = self.provider.allocate_value(COUNT);
        let (value, span) = (u64::from(count), self.span);
        self.instructions.push(BackendInstruction::Constant { result, ty: COUNT, value, span });
        result
    }

    fn binary(
        &mut self,
        operation: Operation,
        left: BackendValueId,
        right: BackendValueId,
    ) -> BackendValueId {
        let ty = self.provider.value_type(left).unwrap_or(self.ty);
        let result = self.provider.allocate_value(ty);
        let span = self.span;
        self.instructions.push(BackendInstruction::IntegerBinary {
            result,
            operation,
            left,
            right,
            ty,
            span,
        });
        result
    }

    fn cast(
        &mut self,
        source: BackendValueId,
        source_type: BackendValueType,
        target_type: BackendValueType,
    ) -> BackendValueId {
        cast(self.provider, source, (source_type, target_type), self.span, self.instructions)
    }

    /// The units, from the lowest, as one number.
    fn join(&mut self, units: &[BackendValueId], unit: u32) -> BackendValueId {
        let mut joined = None;
        for (index, value) in (0..).zip(units) {
            let raised = if index == 0 {
                *value
            } else {
                let count = self.count(index * unit);
                self.binary(Operation::ShiftLeft, *value, count)
            };
            joined = Some(match joined {
                Some(joined) => self.binary(Operation::BitwiseOr, joined, raised),
                None => raised,
            });
        }
        joined.unwrap_or_else(|| self.number(0))
    }

    /// How many bits lie below the run in its first byte, and how many of the byte are left.
    fn shift_counts(
        &mut self,
        position: Position,
        shift: Option<u32>,
    ) -> (BackendValueId, BackendValueId) {
        match (position, shift) {
            (Position::Computed(position, None), _) => {
                let (seven, eight) = (self.count(7), self.count(8));
                let below = self.binary(Operation::BitwiseAnd, position, seven);
                (below, self.binary(Operation::Subtract, eight, below))
            }
            (_, shift) => {
                let shift = shift.unwrap_or(0);
                (self.count(shift), self.count(8 - shift))
            }
        }
    }

    /// The bits of `value`, moved to the place of the run, that the unit `index` holds, with
    /// others above them. A byte is reached in two shifts, each below the width of the type.
    fn unit_of(
        &mut self,
        position: Position,
        value: BackendValueId,
        index: u32,
        unit: u32,
    ) -> BackendValueId {
        let shift = position.shift();
        if shift == Some(0) {
            let count = self.count(index * unit);
            return self.binary(Operation::ShiftRight, value, count);
        }
        let (below, rest) = self.shift_counts(position, shift);
        if index == 0 {
            return self.binary(Operation::ShiftLeft, value, below);
        }
        let count = self.count((index - 1) * unit);
        let value = self.binary(Operation::ShiftRight, value, count);
        self.binary(Operation::ShiftRight, value, rest)
    }

    /// The unit `index` as it is in the storage, with `bits` where `mask` has its bits.
    fn merge(
        &mut self,
        run: &BitRun,
        index: u32,
        bits: BackendValueId,
        (mask, whole): (BackendValueId, BackendValueId),
    ) -> BackendValueId {
        let byte = BackendValueType::Integer { signed: false, width: 8 };
        let held = self.load(run, index, 8, byte);
        let held = self.cast(held, byte, self.ty);
        let beside = self.binary(Operation::BitwiseXor, mask, whole);
        let kept = self.binary(Operation::BitwiseAnd, held, beside);
        let bits = self.binary(Operation::BitwiseAnd, bits, mask);
        self.binary(Operation::BitwiseOr, kept, bits)
    }

    /// The address, in bytes from the start of the storage, of the unit `index` of `run`. The
    /// last unit is the one that holds the last bit, so no access leaves the storage.
    fn place(&mut self, run: &BitRun, index: u32, unit: u32) -> BackendValueId {
        let distance = (index * unit).min(u32::from(run.width) - 1);
        let end = run.storage.size - unit / 8;
        match run.position {
            Position::Known(position) => {
                let byte = (position + distance) / 8;
                self.count(if run.big_endian { end - byte } else { byte })
            }
            Position::Computed(position, _) => {
                let distance = self.count(distance);
                let bit = self.binary(Operation::Add, position, distance);
                let three = self.count(3);
                let byte = self.binary(Operation::ShiftRight, bit, three);
                if !run.big_endian {
                    return byte;
                }
                let end = self.count(end);
                self.binary(Operation::Subtract, end, byte)
            }
        }
    }

    fn load(
        &mut self,
        run: &BitRun,
        index: u32,
        unit: u32,
        ty: BackendValueType,
    ) -> BackendValueId {
        let index = self.place(run, index, unit);
        let result = self.provider.allocate_value(ty);
        self.instructions.push(BackendInstruction::ArrayElementLoad {
            result,
            base: run.base,
            index,
            aggregate_layout: run.storage,
            element_layout: BYTE,
            element_type: ty,
            capacity: run.storage.size,
            big_endian: run.big_endian,
            span: self.span,
        });
        result
    }

    fn store(&mut self, run: &BitRun, index: u32, value: BackendValueId, ty: BackendValueType) {
        let unit = match ty {
            BackendValueType::Integer { width, .. } => u32::from(width),
            _ => 8,
        };
        let index = self.place(run, index, unit);
        self.instructions.push(BackendInstruction::ArrayElementStore {
            base: run.base,
            index,
            aggregate_layout: run.storage,
            element_layout: BYTE,
            element_type: ty,
            value,
            capacity: run.storage.size,
            big_endian: run.big_endian,
            span: self.span,
        });
    }
}

/// The places of the storage that a unit may start at: every byte.
const BYTE: BackendLayout = BackendLayout { size: 1, alignment: 1 };

/// `source` at the type `target_type`, which holds its number.
pub(super) fn cast(
    provider: &mut SharedExpressionProvider<'_>,
    source: BackendValueId,
    (source_type, target_type): (BackendValueType, BackendValueType),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    if source_type == target_type {
        return source;
    }
    let result = provider.allocate_value(target_type);
    instructions.push(BackendInstruction::IntegerCast {
        result,
        source,
        source_type,
        target_type,
        span,
    });
    result
}
