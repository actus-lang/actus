//! Hosted C-ABI bridges for bounded Region range access.

use super::super::super::types::ActusBuffer;
use super::super::descriptor::{RegionDescriptor, RegionError};
use super::access::{REGION_STORE, validate_descriptor, write_u64_result};

fn buffer_slice<'buffer>(buffer: *const ActusBuffer) -> Result<&'buffer [u8], RegionError> {
    let buffer = unsafe { buffer.as_ref() }.ok_or(RegionError::InvalidHandle)?;
    if buffer.length > 0 && buffer.data.is_null() {
        return Err(RegionError::InvalidHandle);
    }
    Ok(unsafe { std::slice::from_raw_parts(buffer.data, buffer.length) })
}

fn buffer_slice_mut<'buffer>(buffer: *mut ActusBuffer) -> Result<&'buffer mut [u8], RegionError> {
    let buffer = unsafe { buffer.as_mut() }.ok_or(RegionError::InvalidHandle)?;
    if buffer.length > 0 && buffer.data.is_null() {
        return Err(RegionError::InvalidHandle);
    }
    Ok(unsafe { std::slice::from_raw_parts_mut(buffer.data, buffer.length) })
}

fn read_range(
    descriptor: &RegionDescriptor,
    start_index: u64,
    element_count: u64,
    destination: *mut ActusBuffer,
) -> Result<u64, RegionError> {
    let mut store = REGION_STORE.lock().map_err(|_| RegionError::BackendFailure)?;
    let region = store.get_mut(descriptor.handle)?;
    let view = region.borrow_abs(descriptor.handle, descriptor.generation)?;
    let destination = buffer_slice_mut(destination)?;
    view.read_range(start_index, element_count, destination)
}

fn write_range(
    descriptor: &mut RegionDescriptor,
    start_index: u64,
    element_count: u64,
    source: *const ActusBuffer,
) -> Result<u64, RegionError> {
    let mut store = REGION_STORE.lock().map_err(|_| RegionError::BackendFailure)?;
    let region = store.get_mut(descriptor.handle)?;
    let source = buffer_slice(source)?;
    let mut view = region.borrow_ins(descriptor.handle, descriptor.generation)?;
    let written = view.write_range(start_index, element_count, source)?;
    descriptor.dirty = 1;
    Ok(written)
}

/// Reads a bounded resident Region range into caller-provided storage.
///
/// The `Result[u64, RegionError]` is written into the caller's slot `output`.
///
/// REQ-FFI-0001
///
/// # Safety
///
/// `output` must point to a writable slot of that layout. `region` and
/// `destination` must be pointers to descriptors and buffers owned by the
/// generated Actus call frame. The buffers must remain valid for the duration
/// of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_read_range(
    output: *mut u8,
    region: *const u8,
    start_index: u64,
    element_count: u64,
    destination: *mut ActusBuffer,
) {
    let outcome = validate_descriptor(region)
        .and_then(|descriptor| read_range(descriptor, start_index, element_count, destination));
    write_u64_result(output, outcome);
}

/// Writes a bounded resident Region range from caller-provided storage.
///
/// The `Result[u64, RegionError]` is written into the caller's slot `output`.
///
/// REQ-FFI-0001
///
/// # Safety
///
/// `output` must point to a writable slot of that layout. `region` and `source`
/// must be pointers to descriptors and buffers owned by the generated Actus
/// call frame. The buffers must remain valid for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_write_range(
    output: *mut u8,
    region: *mut u8,
    start_index: u64,
    element_count: u64,
    source: *const ActusBuffer,
) {
    if validate_descriptor(region).is_err() {
        return write_u64_result(output, Err(RegionError::InvalidDescriptor));
    }
    let descriptor = unsafe { &mut *region.cast::<RegionDescriptor>() };
    write_u64_result(output, write_range(descriptor, start_index, element_count, source));
}
