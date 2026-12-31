//! The numbers that an integer type holds, for the checks of both back ends.

use super::BackendValueType;

/// What a cast has to check: the smallest and the largest number of the target type, each only
/// where the source type holds a number beyond it. The comparison is made at `width` bits, which
/// hold every number of both types, and has the sign of the source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::codegen) struct CastLimits {
    pub(in crate::codegen) source_signed: bool,
    pub(in crate::codegen) width: u8,
    pub(in crate::codegen) smallest: Option<i128>,
    pub(in crate::codegen) largest: Option<u128>,
}

impl BackendValueType {
    /// The smallest and the largest number of an integer type of 1 to 128 bits; a `Bool` is 0 or 1.
    /// REQ-CG-0074
    pub(in crate::codegen) fn integer_bounds(self) -> Option<(i128, u128)> {
        match self {
            Self::Bool => Some((0, 1)),
            Self::Integer { signed: true, width: width @ 1..=128 } => {
                let unused = 128 - u32::from(width);
                Some((i128::MIN >> unused, (i128::MAX >> unused).unsigned_abs()))
            }
            Self::Integer { signed: false, width: width @ 1..=128 } => {
                Some((0, u128::MAX >> (128 - u32::from(width))))
            }
            _ => None,
        }
    }

    /// Whether `number` is a number of this integer type.
    pub(in crate::codegen) fn holds_number(self, number: LiteralNumber) -> bool {
        self.integer_bounds().is_some_and(|(smallest, largest)| match number {
            LiteralNumber { negative: true, magnitude } => magnitude <= smallest.unsigned_abs(),
            LiteralNumber { magnitude, .. } => magnitude <= largest,
        })
    }

    /// REQ-CG-0067: a cast stops the program for each number that `target` does not hold.
    pub(in crate::codegen) fn cast_limits(self, target: Self) -> Option<CastLimits> {
        let (source_smallest, source_largest) = self.integer_bounds()?;
        let (smallest, largest) = target.integer_bounds()?;
        let beyond_64_bits =
            |ty| matches!(ty, Self::Integer { width, .. } if width > u64::BITS as u8);
        Some(CastLimits {
            source_signed: matches!(self, Self::Integer { signed: true, .. }),
            width: if beyond_64_bits(self) || beyond_64_bits(target) { 128 } else { 64 },
            smallest: (source_smallest < smallest).then_some(smallest),
            largest: (source_largest > largest).then_some(largest),
        })
    }
}

/// The number that an integer literal is written as.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::codegen) struct LiteralNumber {
    pub(in crate::codegen) negative: bool,
    pub(in crate::codegen) magnitude: u128,
}

impl LiteralNumber {
    pub(in crate::codegen) fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('-');
        let (negative, digits) = (digits.is_some(), digits.unwrap_or(text));
        let hexadecimal = digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X"));
        let magnitude = match hexadecimal {
            Some(digits) => u128::from_str_radix(digits, 16),
            None => digits.parse(),
        };
        Some(Self { negative, magnitude: magnitude.ok()? })
    }

    /// The number in two's complement at 128 bits.
    pub(in crate::codegen) fn bits(self) -> u128 {
        if self.negative { self.magnitude.wrapping_neg() } else { self.magnitude }
    }

    /// The number that the `value` of a `Constant` of the type `ty` is.
    pub(in crate::codegen) fn of_constant(ty: BackendValueType, value: u64) -> Self {
        let signed = matches!(ty, BackendValueType::Integer { signed: true, .. });
        let number = value.cast_signed();
        if signed && number < 0 {
            Self { negative: true, magnitude: u128::from(number.unsigned_abs()) }
        } else {
            Self { negative: false, magnitude: u128::from(value) }
        }
    }

    /// The `value` of a `Constant` of the type `ty` that is this number, or `None` when 64 bits do
    /// not hold it.
    pub(in crate::codegen) fn constant_value(self, ty: BackendValueType) -> Option<u64> {
        let value = self.bits() as u64;
        (Self::of_constant(ty, value) == self).then_some(value)
    }
}
