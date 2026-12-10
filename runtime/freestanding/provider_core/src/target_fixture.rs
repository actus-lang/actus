//! Build-only fixed target support for resolving the provider ABI object.
//!
//! This module is not a board allocator. It exists to prove that the provider
//! object can be linked against explicit no-heap target support symbols. The
//! provider writes every result into a slot that its caller lends, so no result
//! storage is needed here (REQ-FFI-0001).

use crate::ActusBuffer;

/// Target fixture release hook for a consumed Buffer handle.
///
/// A real board replaces this symbol with its fixed-pool release operation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_buffer_drop(_handle: *mut ActusBuffer) {}
