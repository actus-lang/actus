//! Writes the result of a runtime bridge into the slot that its caller lends.
//!
//! The result of a bridge is a participant handed to the caller, and the
//! caller is its owner, so the caller holds it from the start: a bridge that
//! returns `Result[T, E]` takes the address of a slot of the REQ-CG-0022
//! layout as its hidden first argument, writes the tag and the payload there
//! and returns nothing (REQ-FFI-0001). No block exists between the two.

use std::mem::size_of;
use std::ptr;

use super::result_tags::{RESULT_ERR, RESULT_OK};

/// The layout of one `Result[T, E]` that a runtime bridge writes: a `u32` tag
/// at offset 0 and the payload of either variant at `payload_offset`, in a
/// slot of `size` bytes (REQ-CG-0022).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RuntimeResultLayout {
    /// The size of the caller's slot in bytes.
    pub size: usize,
    /// The offset of the payload of the `Ok` and the `Err` variant.
    pub payload_offset: usize,
}

const POINTER_BYTES: usize = size_of::<*mut u8>();
const TAG_BYTES: usize = 4;
const REGION_PAYLOAD_OFFSET: usize = if POINTER_BYTES > TAG_BYTES { POINTER_BYTES } else { 4 };

/// A result whose largest payload is four bytes wide: `Result[Int, RegionError]`
/// and `Result[u8 | u16 | u32 | Void, VolatileError]`.
pub const RESULT_WORD_LAYOUT: RuntimeResultLayout =
    RuntimeResultLayout { size: 8, payload_offset: 4 };
/// A result with a `u64` payload: `Result[u64, RegionError]` and
/// `Result[u64, VolatileError]`.
pub const RESULT_U64_LAYOUT: RuntimeResultLayout =
    RuntimeResultLayout { size: 16, payload_offset: 8 };
/// `Result[Region[T], RegionError]`, whose `Ok` payload is the descriptor
/// pointer of the target.
pub const RESULT_REGION_LAYOUT: RuntimeResultLayout = RuntimeResultLayout {
    size: REGION_PAYLOAD_OFFSET + POINTER_BYTES,
    payload_offset: REGION_PAYLOAD_OFFSET,
};

/// `Result[Boxed[T], BoxedError]`, whose `Ok` payload is the block of the box.
pub const RESULT_BOXED_LAYOUT: RuntimeResultLayout = RESULT_REGION_LAYOUT;

/// Every return type of a standard-library runtime bridge, as the standard
/// library spells it, with the layout that the runtime writes for it.
///
/// REQ-FFI-0001
pub const RUNTIME_RESULT_LAYOUTS: [(&str, RuntimeResultLayout); 9] = [
    ("Result[Int, RegionError]", RESULT_WORD_LAYOUT),
    ("Result[u64, RegionError]", RESULT_U64_LAYOUT),
    ("Result[Region[T], RegionError]", RESULT_REGION_LAYOUT),
    ("Result[u8, VolatileError]", RESULT_WORD_LAYOUT),
    ("Result[u16, VolatileError]", RESULT_WORD_LAYOUT),
    ("Result[u32, VolatileError]", RESULT_WORD_LAYOUT),
    ("Result[u64, VolatileError]", RESULT_U64_LAYOUT),
    ("Result[Void, VolatileError]", RESULT_WORD_LAYOUT),
    ("Result[Boxed[T], BoxedError]", RESULT_BOXED_LAYOUT),
];

/// Writes `Ok(payload)` into `slot`: the tag and the payload's own bytes, no
/// byte outside `layout`. A null slot receives nothing.
///
/// REQ-FFI-0001
pub(crate) fn write_ok<T: Copy>(slot: *mut u8, layout: RuntimeResultLayout, payload: T) {
    debug_assert!(layout.payload_offset + size_of::<T>() <= layout.size);
    if slot.is_null() {
        return;
    }
    unsafe {
        ptr::write_unaligned(slot.cast::<u32>(), RESULT_OK);
        ptr::write_unaligned(slot.add(layout.payload_offset).cast::<T>(), payload);
    }
}

/// Writes `Ok` without a payload, the `Ok` of a `Result[Void, E]`.
///
/// REQ-FFI-0001
pub(crate) fn write_ok_unit(slot: *mut u8) {
    if !slot.is_null() {
        unsafe { ptr::write_unaligned(slot.cast::<u32>(), RESULT_OK) };
    }
}

/// Writes `Err(code)` into `slot`, the `u32` variant index of the error enum
/// at the payload offset that the `Ok` payload shares.
///
/// REQ-FFI-0001
pub(crate) fn write_err(slot: *mut u8, layout: RuntimeResultLayout, code: u32) {
    debug_assert!(layout.payload_offset + size_of::<u32>() <= layout.size);
    if slot.is_null() {
        return;
    }
    unsafe {
        ptr::write_unaligned(slot.cast::<u32>(), RESULT_ERR);
        ptr::write_unaligned(slot.add(layout.payload_offset).cast::<u32>(), code);
    }
}
