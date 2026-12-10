//! Hosted bridges for explicit resident-window pinning.

use super::super::descriptor::RegionError;
use super::access::{REGION_STORE, validate_descriptor, write_int_result};

/// Pins a resident window until the matching unpin or terminal cleanup.
///
/// The `Result[Int, RegionError]` is written into the caller's slot `result`.
///
/// REQ-FFI-0001
///
/// # Safety
///
/// `result` must point to a writable slot of that layout, and `region` must
/// point to a live runtime-owned Region descriptor.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_pin(result: *mut u8, region: *mut u8) {
    let outcome = validate_descriptor(region).and_then(|descriptor| {
        let mut store = REGION_STORE.lock().map_err(|_| RegionError::BackendFailure)?;
        store.get_mut(descriptor.handle)?.pin(descriptor.generation)?;
        unsafe { region.add(59).write(1) };
        Ok(0)
    });
    write_int_result(result, outcome);
}

/// Releases a resident-window pin without changing its generation.
///
/// The `Result[Int, RegionError]` is written into the caller's slot `result`.
///
/// REQ-FFI-0001
///
/// # Safety
///
/// `result` must point to a writable slot of that layout, and `region` must
/// point to a live runtime-owned Region descriptor.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_unpin(result: *mut u8, region: *mut u8) {
    let outcome = validate_descriptor(region).and_then(|descriptor| {
        let mut store = REGION_STORE.lock().map_err(|_| RegionError::BackendFailure)?;
        store.get_mut(descriptor.handle)?.unpin(descriptor.generation)?;
        unsafe { region.add(59).write(0) };
        Ok(0)
    });
    write_int_result(result, outcome);
}

/// Returns one when the resident window is pinned against remap and eviction.
///
/// The `Result[Int, RegionError]` is written into the caller's slot `result`.
///
/// REQ-FFI-0001
///
/// # Safety
///
/// `result` must point to a writable slot of that layout, and `region` must
/// point to a live runtime-owned Region descriptor.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_pinned(result: *mut u8, region: *const u8) {
    let outcome = validate_descriptor(region).map(|descriptor| i32::from(descriptor.pinned));
    write_int_result(result, outcome);
}
