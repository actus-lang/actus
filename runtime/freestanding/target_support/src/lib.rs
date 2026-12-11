#![no_std]

//! Minimal target-owned Buffer and box symbols for freestanding linkage.
//!
//! A runtime bridge writes its result into a slot that the caller lends
//! (REQ-FFI-0001), so the target provides no result storage.

/// ABI-compatible caller-owned Buffer handle consumed by region_open.
#[repr(C)]
pub struct ActusBuffer {
    pub data: *mut u8,
    pub length: usize,
    pub capacity: usize,
}

/// Releases a consumed Buffer through the target-owned buffer policy.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_buffer_drop(_handle: *mut ActusBuffer) {}

mod boxed;

/// Answers a request for the block of a box: this target support has no
/// allocator, so the answer is always the error (REQ-STD-0024). A target that
/// has one provides its own symbol, which writes the tag `0` and the address of
/// a zeroed block of `size` bytes at `alignment` instead.
///
/// # Safety
///
/// `result` must be null or the slot of a `Result[Boxed[T], BoxedError]`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_boxed_allocate(result: *mut u8, size: u64, alignment: u64) {
    unsafe { boxed::allocate(result, size, alignment) };
}

/// Frees the block of a box. There is none, because no block was handed out.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_boxed_drop(_block: *mut u8, _size: usize, _alignment: usize) {}
