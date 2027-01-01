//! The fields of a pack (ADR-0042): runs of bits in one storage, which the declared layout places.

mod arrays;
mod fields;

pub(super) use arrays::PackedArray;
pub(super) use fields::PackedField;
