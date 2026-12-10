//! Hosted C-ABI bridges for the standard logical-region facade.

use std::ptr;

use super::super::super::allocation::take_buffer;
use super::super::super::capabilities::decode_region_handle;
use super::super::super::result_slot::{
    RESULT_REGION_LAYOUT, RESULT_U64_LAYOUT, RESULT_WORD_LAYOUT, write_err, write_ok,
};
use super::super::super::types::ActusBuffer;
use super::super::access::InMemoryRegion;
use super::super::descriptor::{RegionDescriptor, RegionError, RegionHandle};

const REGION_WINDOW_START_OFFSET: usize = 32;
const REGION_WINDOW_COUNT_OFFSET: usize = 40;
const REGION_GENERATION_OFFSET: usize = 48;
const REGION_DIRTY_OFFSET: usize = 56;

pub(crate) static REGION_STORE: std::sync::Mutex<RegionStore> =
    std::sync::Mutex::new(RegionStore::new());

pub(super) struct RegionStore {
    slots: [Option<InMemoryRegion>; super::super::super::capabilities::REGION_CAPABILITY_CAPACITY],
    generations: [u32; super::super::super::capabilities::REGION_CAPABILITY_CAPACITY],
    descriptors: [Option<usize>; super::super::super::capabilities::REGION_CAPABILITY_CAPACITY],
}

impl RegionStore {
    const fn new() -> Self {
        Self {
            slots: [const { None }; super::super::super::capabilities::REGION_CAPABILITY_CAPACITY],
            generations: [0; super::super::super::capabilities::REGION_CAPABILITY_CAPACITY],
            descriptors: [None; super::super::super::capabilities::REGION_CAPABILITY_CAPACITY],
        }
    }

    pub(super) fn allocate(
        &mut self,
        backing: Vec<u8>,
        element_stride: u64,
        element_alignment: u64,
        logical_length: u64,
        window_start: u64,
        window_count: u64,
    ) -> Result<RegionDescriptor, RegionError> {
        let index = self
            .slots
            .iter()
            .enumerate()
            .find_map(|(index, slot)| {
                (slot.is_none() && self.descriptors[index].is_none()).then_some(index)
            })
            .ok_or(RegionError::CapabilityExhausted)?;
        let generation = self.generations[index]
            .checked_add(1)
            .ok_or(RegionError::CapabilityGenerationExhausted)?;
        let handle = super::super::super::capabilities::encode_region_handle(index, generation);
        let region = InMemoryRegion::from_backing(
            handle,
            backing,
            element_stride,
            element_alignment,
            logical_length,
            window_start,
            window_count,
        )?;
        let descriptor = region.descriptor();
        self.generations[index] = generation;
        self.slots[index] = Some(region);
        Ok(descriptor)
    }

    pub(crate) fn get_mut(
        &mut self,
        handle: RegionHandle,
    ) -> Result<&mut InMemoryRegion, RegionError> {
        let index = decode_store_handle(handle)?;
        let region = self.slots[index].as_mut().ok_or(RegionError::InvalidHandle)?;
        if region.descriptor().handle != handle {
            return Err(RegionError::InvalidHandle);
        }
        Ok(region)
    }

    pub(super) fn attach_descriptor(
        &mut self,
        handle: RegionHandle,
        descriptor: *mut RegionDescriptor,
    ) -> Result<(), RegionError> {
        let index = decode_store_handle(handle)?;
        if self.slots[index].is_none() || self.descriptors[index].is_some() {
            return Err(RegionError::InvalidHandle);
        }
        self.descriptors[index] = Some(descriptor as usize);
        Ok(())
    }

    fn remove(&mut self, handle: RegionHandle) -> Result<Option<usize>, RegionError> {
        let index = decode_store_handle(handle)?;
        if let Some(region) = self.slots[index].take() {
            if region.descriptor().handle != handle {
                self.slots[index] = Some(region);
                return Err(RegionError::InvalidHandle);
            }
            return Ok(self.descriptors[index].take());
        }
        self.descriptors[index].take().ok_or(RegionError::InvalidHandle).map(Some)
    }

    fn remove_descriptor(&mut self, descriptor: usize) -> Result<Option<usize>, RegionError> {
        let index = self
            .descriptors
            .iter()
            .position(|candidate| *candidate == Some(descriptor))
            .ok_or(RegionError::InvalidDescriptor)?;
        let _ = self.slots[index].take();
        Ok(self.descriptors[index].take())
    }

    pub(super) fn close(
        &mut self,
        handle: RegionHandle,
        generation: u64,
        descriptor: usize,
    ) -> Result<(), RegionError> {
        let index = decode_store_handle(handle)?;
        let region = self.slots[index].as_ref().ok_or(RegionError::InvalidHandle)?;
        if region.descriptor().handle != handle || self.descriptors[index] != Some(descriptor) {
            return Err(RegionError::InvalidHandle);
        }
        if region.descriptor().generation != generation {
            return Err(RegionError::StaleGeneration);
        }
        if region.descriptor().pinned != 0 {
            return Err(RegionError::WindowBusy);
        }
        self.slots[index].take().ok_or(RegionError::InvalidHandle)?;
        Ok(())
    }
}

fn decode_store_handle(handle: RegionHandle) -> Result<usize, RegionError> {
    if handle == 0 {
        return Err(RegionError::InvalidHandle);
    }
    let (index, _) = decode_region_handle(handle)?;
    if index >= super::super::super::capabilities::REGION_CAPABILITY_CAPACITY {
        return Err(RegionError::InvalidHandle);
    }
    Ok(index)
}

/// Writes a `Result[Int, RegionError]` into the caller's slot.
///
/// REQ-FFI-0001
pub(crate) fn write_int_result(result: *mut u8, outcome: Result<i32, RegionError>) {
    match outcome {
        Ok(value) => write_ok(result, RESULT_WORD_LAYOUT, value),
        Err(error) => write_err(result, RESULT_WORD_LAYOUT, error_code(error)),
    }
}

/// Writes a `Result[u64, RegionError]` into the caller's slot.
///
/// REQ-FFI-0001
pub(crate) fn write_u64_result(result: *mut u8, outcome: Result<u64, RegionError>) {
    match outcome {
        Ok(value) => write_ok(result, RESULT_U64_LAYOUT, value),
        Err(error) => write_err(result, RESULT_U64_LAYOUT, error_code(error)),
    }
}

fn error_code(error: RegionError) -> u32 {
    match error {
        RegionError::InvalidDescriptor => 0,
        RegionError::InvalidHandle => 1,
        RegionError::StaleGeneration => 2,
        RegionError::InvalidWindow | RegionError::LogicalIndexOutOfBounds => 3,
        RegionError::OffsetOverflow => 4,
        RegionError::BufferTooSmall => 5,
        RegionError::CapabilityExhausted => 6,
        RegionError::GenerationExhausted | RegionError::CapabilityGenerationExhausted => 7,
        RegionError::BackendFailure | RegionError::UnsupportedAddressWidth => 8,
        RegionError::WindowBusy => 9,
        RegionError::BulkLimitExceeded => 10,
    }
}

pub(crate) fn validate_descriptor(
    region: *const u8,
) -> Result<&'static RegionDescriptor, RegionError> {
    if region.is_null() {
        return Err(RegionError::InvalidDescriptor);
    }
    Ok(unsafe { &*region.cast::<RegionDescriptor>() })
}

/// Releases a region descriptor and its bounded capability during cleanup.
///
/// # Safety
///
/// `region` must be a descriptor pointer previously returned by the region
/// runtime. Invalid or repeated descriptors are rejected without dereferencing
/// an unknown pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_drop(region: *mut u8) -> i32 {
    let Ok(mut store) = REGION_STORE.lock() else { return -1 };
    let Ok(descriptor) = store.remove_descriptor(region as usize) else {
        return -1;
    };
    if let Some(descriptor) = descriptor {
        unsafe { drop(Box::from_raw(descriptor as *mut RegionDescriptor)) };
    }
    0
}

/// Opens a region and writes the native `Result[Region[T], RegionError]` into
/// the caller's slot `result`: `Ok` holds the descriptor pointer.
///
/// REQ-FFI-0001
///
/// # Safety
///
/// `result` must point to a writable slot of the `Result[Region[T],
/// RegionError]` layout, and `backing` must be null or a live buffer whose
/// ownership is handed to this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_open(
    result: *mut u8,
    backing: *mut ActusBuffer,
    element_stride: u64,
    element_alignment: u64,
    logical_length: u64,
    window_start: u64,
    window_count: u64,
) {
    let Some(backing_bytes) = (unsafe { take_buffer(backing) }) else {
        return write_err(result, RESULT_REGION_LAYOUT, error_code(RegionError::InvalidHandle));
    };
    let opened =
        REGION_STORE.lock().map_err(|_| RegionError::BackendFailure).and_then(|mut store| {
            let descriptor = store.allocate(
                backing_bytes,
                element_stride,
                element_alignment,
                logical_length,
                window_start,
                window_count,
            )?;
            let handle = descriptor.handle;
            let descriptor_pointer = Box::into_raw(Box::new(descriptor));
            if store.attach_descriptor(handle, descriptor_pointer).is_err() {
                unsafe { drop(Box::from_raw(descriptor_pointer)) };
                let _ = store.remove(handle);
                return Err(RegionError::BackendFailure);
            }
            Ok(descriptor_pointer)
        });
    match opened {
        Ok(descriptor) => write_ok(result, RESULT_REGION_LAYOUT, descriptor),
        Err(error) => write_err(result, RESULT_REGION_LAYOUT, error_code(error)),
    }
}

/// Reads one resident element into the caller-provided buffer and writes the
/// `Result[Int, RegionError]` into the caller's slot `result`.
///
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_read(
    result: *mut u8,
    region: *const u8,
    index: u64,
    destination: *mut ActusBuffer,
) {
    let outcome = validate_descriptor(region)
        .and_then(|descriptor| read_region(descriptor, index, destination));
    write_int_result(result, outcome.map(|()| 0));
}

fn read_region(
    descriptor: &RegionDescriptor,
    index: u64,
    destination: *mut ActusBuffer,
) -> Result<(), RegionError> {
    let mut store = REGION_STORE.lock().map_err(|_| RegionError::BackendFailure)?;
    let region = store.get_mut(descriptor.handle)?;
    let view = region.borrow_abs(descriptor.handle, descriptor.generation)?;
    if destination.is_null() {
        return Err(RegionError::InvalidHandle);
    }
    let destination = unsafe { &mut *destination };
    if destination.length > 0 && destination.data.is_null() {
        return Err(RegionError::InvalidHandle);
    }
    let destination_slice =
        unsafe { std::slice::from_raw_parts_mut(destination.data, destination.length) };
    view.read(index, destination_slice)
}

/// Writes one resident element from the caller-provided buffer and writes the
/// `Result[Int, RegionError]` into the caller's slot `result`.
///
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_write(
    result: *mut u8,
    region: *mut u8,
    index: u64,
    source: *const ActusBuffer,
) {
    if region.is_null() {
        return write_int_result(result, Err(RegionError::InvalidDescriptor));
    }
    let outcome = write_region(region.cast::<RegionDescriptor>(), index, source);
    write_int_result(result, outcome.map(|()| 0));
}

fn write_region(
    descriptor: *mut RegionDescriptor,
    index: u64,
    source: *const ActusBuffer,
) -> Result<(), RegionError> {
    let descriptor_ref = unsafe { &mut *descriptor };
    let mut store = REGION_STORE.lock().map_err(|_| RegionError::BackendFailure)?;
    let region = store.get_mut(descriptor_ref.handle)?;
    let source = unsafe { source.as_ref() }.ok_or(RegionError::InvalidHandle)?;
    if source.length > 0 && source.data.is_null() {
        return Err(RegionError::InvalidHandle);
    }
    let source_slice = unsafe { std::slice::from_raw_parts(source.data, source.length) };
    let mut view = region.borrow_ins(descriptor_ref.handle, descriptor_ref.generation)?;
    view.write(index, source_slice)?;
    descriptor_ref.dirty = 1;
    Ok(())
}

/// Publishes dirty bytes and writes the next generation, as a
/// `Result[u64, RegionError]`, into the caller's slot `result`.
///
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_publish(result: *mut u8, region: *mut u8) {
    let outcome = validate_descriptor(region).and_then(|descriptor| {
        let mut store = REGION_STORE.lock().map_err(|_| RegionError::BackendFailure)?;
        let backend = store.get_mut(descriptor.handle)?;
        let next = backend.publish(descriptor.generation)?;
        unsafe { ptr::write_unaligned(region.add(REGION_GENERATION_OFFSET).cast::<u64>(), next) };
        unsafe { ptr::write_unaligned(region.add(REGION_DIRTY_OFFSET), 0) };
        Ok(next)
    });
    write_u64_result(result, outcome);
}

/// Cancels dirty bytes, keeps the current generation and writes the
/// `Result[Int, RegionError]` into the caller's slot `result`.
///
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_cancel(result: *mut u8, region: *mut u8) {
    let outcome = validate_descriptor(region).and_then(|descriptor| {
        let mut store = REGION_STORE.lock().map_err(|_| RegionError::BackendFailure)?;
        store.get_mut(descriptor.handle)?.cancel(descriptor.generation)?;
        unsafe { ptr::write_unaligned(region.add(REGION_DIRTY_OFFSET), 0) };
        Ok(0)
    });
    write_int_result(result, outcome);
}

/// Replaces a clean resident window, advances its generation and writes the
/// next generation, as a `Result[u64, RegionError]`, into the caller's slot
/// `result`.
///
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_remap(
    result: *mut u8,
    region: *mut u8,
    backing: *mut ActusBuffer,
    window_start: u64,
    window_count: u64,
) {
    let Some(descriptor) = validate_descriptor(region).ok() else {
        return write_u64_result(result, Err(RegionError::InvalidDescriptor));
    };
    let Some(backing_bytes) = (unsafe { take_buffer(backing) }) else {
        return write_u64_result(result, Err(RegionError::InvalidHandle));
    };
    let outcome =
        REGION_STORE.lock().map_err(|_| RegionError::BackendFailure).and_then(|mut store| {
            store.get_mut(descriptor.handle).and_then(|backend| {
                backend.remap(descriptor.generation, backing_bytes, window_start, window_count)
            })
        });
    if let Ok(next) = outcome {
        unsafe {
            ptr::write_unaligned(
                region.add(REGION_WINDOW_START_OFFSET).cast::<u64>(),
                window_start,
            );
            ptr::write_unaligned(
                region.add(REGION_WINDOW_COUNT_OFFSET).cast::<u64>(),
                window_count,
            );
            ptr::write_unaligned(region.add(REGION_GENERATION_OFFSET).cast::<u64>(), next);
            ptr::write_unaligned(region.add(REGION_DIRTY_OFFSET), 0);
        }
    }
    write_u64_result(result, outcome);
}

fn inspect_u64(result: *mut u8, region: *const u8, value: impl FnOnce(&RegionDescriptor) -> u64) {
    write_u64_result(result, validate_descriptor(region).map(value));
}

/// Writes the logical element count of a validated descriptor into the
/// caller's slot `result`.
///
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_logical_length(result: *mut u8, region: *const u8) {
    inspect_u64(result, region, |descriptor| descriptor.logical_length)
}

/// Writes the first logical index in the resident window into the caller's
/// slot `result`.
///
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_window_start(result: *mut u8, region: *const u8) {
    inspect_u64(result, region, |descriptor| descriptor.window_start)
}

/// Writes the element count in the resident window into the caller's slot
/// `result`.
///
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_window_count(result: *mut u8, region: *const u8) {
    inspect_u64(result, region, |descriptor| descriptor.window_count)
}

/// Writes the current publication generation into the caller's slot `result`.
///
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_generation(result: *mut u8, region: *const u8) {
    inspect_u64(result, region, |descriptor| descriptor.generation)
}

/// Writes one into the caller's slot `result` when resident bytes are dirty.
///
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_dirty(result: *mut u8, region: *const u8) {
    let outcome = validate_descriptor(region).map(|descriptor| i32::from(descriptor.dirty));
    write_int_result(result, outcome);
}

/// Closes a capability while leaving descriptor cleanup to lexical ownership
/// teardown, and writes the `Result[Int, RegionError]` into the caller's slot
/// `result`.
///
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_close(result: *mut u8, region: *mut u8) {
    let outcome = validate_descriptor(region).and_then(|descriptor| {
        let mut store = REGION_STORE.lock().map_err(|_| RegionError::BackendFailure)?;
        store.close(descriptor.handle, descriptor.generation, region as usize)?;
        Ok(0)
    });
    write_int_result(result, outcome);
}
