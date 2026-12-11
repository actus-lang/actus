//! The block that a `Boxed[T]` owns (ADR-0147).
//!
//! The compiler builds the value in the block and ends it before the block is
//! freed, so the runtime sees only bytes: how many, and how they are aligned.

use std::alloc::Layout;

use super::result_slot::{RESULT_BOXED_LAYOUT, write_err, write_ok};

/// The variant of the Actus `BoxedError` that says there is no block.
const ALLOCATION_FAILURE: u32 = 0;

/// Writes a `Result[Boxed[T], BoxedError]` into the caller's slot: a zeroed
/// block of `size` bytes, or `AllocationFailure` when there is none. It never
/// traps.
///
/// REQ-STD-0018, REQ-STD-0022, REQ-FFI-0001
#[unsafe(no_mangle)]
pub extern "C" fn actus_boxed_allocate(result: *mut u8, size: u64, alignment: u64) {
    let block = allocate(size, alignment);
    if block.is_null() {
        write_err(result, RESULT_BOXED_LAYOUT, ALLOCATION_FAILURE);
    } else {
        write_ok(result, RESULT_BOXED_LAYOUT, block);
    }
}

fn allocate(size: u64, alignment: u64) -> *mut u8 {
    #[cfg(actus_test_faults)]
    if super::fs::test_faults::take_fault(super::fs::test_faults::FAULT_ALLOCATION_FAILURE) {
        return std::ptr::null_mut();
    }
    match block_layout(size, alignment) {
        Some(layout) => unsafe { std::alloc::alloc_zeroed(layout) },
        None => std::ptr::null_mut(),
    }
}

/// The layout of a block; a value without bytes still owns a block of one.
fn block_layout(size: u64, alignment: u64) -> Option<Layout> {
    let size = usize::try_from(size.max(1)).ok()?;
    let alignment = usize::try_from(alignment).ok()?;
    Layout::from_size_align(size, alignment).ok()
}

/// Frees a block that [`actus_boxed_allocate`] handed out.
///
/// # Safety
///
/// `block` must be a block of [`actus_boxed_allocate`] for the same
/// `size` and `alignment` that was not freed before.
///
/// REQ-STD-0018
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_boxed_drop(block: *mut u8, size: usize, alignment: usize) {
    let layout = block_layout(size as u64, alignment as u64).filter(|_| !block.is_null());
    // The compiler releases only blocks that it was handed, at their own layout.
    let Some(layout) = layout else { std::process::abort() };
    unsafe { std::alloc::dealloc(block, layout) };
}
