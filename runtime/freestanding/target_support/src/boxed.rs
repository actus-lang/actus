// The block of a box on a target without an allocator (ADR-0147). This file is
// also included by the compiler's tests, so it declares no exported symbol.

/// The offset of the payload in the slot of a `Result[Boxed[T], BoxedError]`:
/// a `u32` tag, then the payload at the alignment of a pointer.
const PAYLOAD_OFFSET: usize = core::mem::size_of::<*mut u8>();

#[allow(dead_code)]
mod result_tags {
    include!("../../../../src/runtime/result_tags.rs");
}

/// Answers every request for the block of a box with
/// `Err(BoxedError.AllocationFailure)` (REQ-STD-0024).
///
/// # Safety
///
/// `result` must be null or the slot of a `Result[Boxed[T], BoxedError]`.
pub unsafe fn allocate(result: *mut u8, _size: u64, _alignment: u64) {
    const ALLOCATION_FAILURE: u32 = 0;
    if result.is_null() {
        return;
    }
    unsafe {
        result.cast::<u32>().write_unaligned(result_tags::RESULT_ERR);
        result.add(PAYLOAD_OFFSET).cast::<u32>().write_unaligned(ALLOCATION_FAILURE);
    }
}
