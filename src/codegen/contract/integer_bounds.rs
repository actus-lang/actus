//! The numbers that an integer type holds, for the checks of both back ends.

use super::BackendValueType;

/// What a cast has to check: the smallest and the largest number of the target type, each only
/// where the source type holds a number beyond it. The comparison has the sign of the source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::codegen) struct CastLimits {
    pub(in crate::codegen) source_signed: bool,
    pub(in crate::codegen) smallest: Option<i64>,
    pub(in crate::codegen) largest: Option<u64>,
}

impl BackendValueType {
    /// The smallest and the largest number of an integer type of 1 to 64 bits; a `Bool` is 0 or 1.
    pub(in crate::codegen) fn integer_bounds(self) -> Option<(i64, u64)> {
        match self {
            Self::Bool => Some((0, 1)),
            Self::Integer { signed: true, width: width @ 1..=64 } => {
                let unused = 64 - u32::from(width);
                Some((i64::MIN >> unused, (i64::MAX >> unused).unsigned_abs()))
            }
            Self::Integer { signed: false, width: width @ 1..=64 } => {
                Some((0, u64::MAX >> (64 - u32::from(width))))
            }
            _ => None,
        }
    }

    /// REQ-CG-0067: a cast stops the program for each number that `target` does not hold.
    pub(in crate::codegen) fn cast_limits(self, target: Self) -> Option<CastLimits> {
        let (source_smallest, source_largest) = self.integer_bounds()?;
        let (smallest, largest) = target.integer_bounds()?;
        Some(CastLimits {
            source_signed: matches!(self, Self::Integer { signed: true, .. }),
            smallest: (source_smallest < smallest).then_some(smallest),
            largest: (source_largest > largest).then_some(largest),
        })
    }
}
