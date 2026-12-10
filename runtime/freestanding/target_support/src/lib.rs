#![no_std]

//! Minimal target-owned Buffer symbols for freestanding linkage.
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
