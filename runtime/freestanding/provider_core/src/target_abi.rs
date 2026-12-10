//! Fixed-storage C ABI adapter for single-threaded freestanding targets.

#![allow(unsafe_op_in_unsafe_fn)]

use core::mem::MaybeUninit;
use core::ptr;

use crate::{ActusBuffer, Provider, ProviderError, RegionAbiLayout, RegionDescriptor};

const TARGET_SLOTS: usize = 8usize;
const TARGET_WINDOW_WORDS: usize = 128usize;
const TARGET_WINDOW_BYTES: usize = TARGET_WINDOW_WORDS * 8usize;
const REGION_GENERATION_OFFSET: usize = 40usize;
const REGION_DIRTY_OFFSET: usize = 48usize;

unsafe extern "C" {
    fn actus_buffer_drop(handle: *mut ActusBuffer);
}

static mut INITIALIZED: bool = false;
static mut PROVIDER: MaybeUninit<Provider<'static, TARGET_SLOTS>> = MaybeUninit::uninit();
static mut RESIDENT: [[u64; TARGET_WINDOW_WORDS]; TARGET_SLOTS] =
    [[0u64; TARGET_WINDOW_WORDS]; TARGET_SLOTS];
static mut PUBLISHED: [[u64; TARGET_WINDOW_WORDS]; TARGET_SLOTS] =
    [[0u64; TARGET_WINDOW_WORDS]; TARGET_SLOTS];
static mut USED: [bool; TARGET_SLOTS] = [false; TARGET_SLOTS];
static mut DESCRIPTORS: [MaybeUninit<RegionDescriptor>; TARGET_SLOTS] =
    [const { MaybeUninit::uninit() }; TARGET_SLOTS];

unsafe fn provider_mut() -> &'static mut Provider<'static, TARGET_SLOTS> {
    if !*ptr::addr_of!(INITIALIZED) {
        (*ptr::addr_of_mut!(PROVIDER)).write(Provider::new());
        *ptr::addr_of_mut!(INITIALIZED) = true;
    }
    &mut *(*ptr::addr_of_mut!(PROVIDER)).as_mut_ptr()
}

unsafe fn slot_bytes(slot: usize) -> (&'static mut [u8], &'static mut [u8]) {
    let resident =
        ptr::addr_of_mut!(RESIDENT).cast::<u64>().add(slot * TARGET_WINDOW_WORDS).cast::<u8>();
    let published =
        ptr::addr_of_mut!(PUBLISHED).cast::<u64>().add(slot * TARGET_WINDOW_WORDS).cast::<u8>();
    (
        core::slice::from_raw_parts_mut(resident, TARGET_WINDOW_BYTES),
        core::slice::from_raw_parts_mut(published, TARGET_WINDOW_BYTES),
    )
}

unsafe fn first_free_slot() -> Option<usize> {
    let used = ptr::read(ptr::addr_of!(USED));
    (0usize..TARGET_SLOTS).find(|slot| !used[*slot])
}

unsafe fn mark_slot(slot: usize, used: bool) {
    *ptr::addr_of_mut!(USED).cast::<bool>().add(slot) = used;
}

unsafe fn read_descriptor(region: *const u8) -> Result<RegionDescriptor, ProviderError> {
    if region.is_null() {
        return Err(ProviderError::InvalidDescriptor);
    }
    Ok(ptr::read_unaligned(region.cast::<RegionDescriptor>()))
}

unsafe fn write_descriptor(region: *mut u8, descriptor: RegionDescriptor) {
    ptr::write_unaligned(region.cast::<RegionDescriptor>(), descriptor);
}

/// Writes `Ok(payload)` into the caller's slot: the tag and the payload at
/// `payload_offset`, no byte outside the slot. REQ-FFI-0001
unsafe fn write_ok<T: Copy>(result: *mut u8, payload_offset: usize, payload: T) {
    if result.is_null() {
        return;
    }
    ptr::write_unaligned(result.cast::<u32>(), RegionAbiLayout::OK_DISCRIMINANT);
    ptr::write_unaligned(result.add(payload_offset).cast::<T>(), payload);
}

/// Writes `Err(error)` into the caller's slot, the error code at the payload
/// offset that the `Ok` payload shares. REQ-FFI-0001
unsafe fn write_err(result: *mut u8, payload_offset: usize, error: ProviderError) {
    if result.is_null() {
        return;
    }
    ptr::write_unaligned(result.cast::<u32>(), RegionAbiLayout::ERR_DISCRIMINANT);
    ptr::write_unaligned(
        result.add(payload_offset).cast::<u32>(),
        RegionAbiLayout::error_code(error),
    );
}

/// Writes a `Result[Int, RegionError]` into the caller's slot.
unsafe fn write_int_result(result: *mut u8, outcome: Result<i32, ProviderError>) {
    match outcome {
        Ok(value) => write_ok(result, RegionAbiLayout::INT_PAYLOAD_OFFSET, value),
        Err(error) => write_err(result, RegionAbiLayout::INT_PAYLOAD_OFFSET, error),
    }
}

/// Writes a `Result[u64, RegionError]` into the caller's slot.
unsafe fn write_u64_result(result: *mut u8, outcome: Result<u64, ProviderError>) {
    match outcome {
        Ok(value) => write_ok(result, RegionAbiLayout::U64_PAYLOAD_OFFSET, value),
        Err(error) => write_err(result, RegionAbiLayout::U64_PAYLOAD_OFFSET, error),
    }
}

/// Opens a fixed 1024-byte region window, consumes the backing Buffer on
/// success and writes the `Result[Region[T], RegionError]` into the caller's
/// slot `result`. REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_open(
    result: *mut u8,
    backing: *mut ActusBuffer,
    element_stride: u64,
    logical_length: u64,
    window_start: u64,
    window_count: u64,
) {
    let offset = RegionAbiLayout::REGION_PAYLOAD_OFFSET;
    match unsafe { open_slot(backing, element_stride, logical_length, window_start, window_count) }
    {
        Ok(descriptor) => unsafe { write_ok(result, offset, descriptor) },
        Err(error) => unsafe { write_err(result, offset, error) },
    }
}

unsafe fn open_slot(
    backing: *mut ActusBuffer,
    element_stride: u64,
    logical_length: u64,
    window_start: u64,
    window_count: u64,
) -> Result<*mut RegionDescriptor, ProviderError> {
    let buffer = unsafe { backing.as_ref() }.ok_or(ProviderError::InvalidHandle)?;
    if buffer.length != TARGET_WINDOW_BYTES
        || buffer.length > buffer.capacity
        || (buffer.length > 0usize && buffer.data.is_null())
    {
        return Err(ProviderError::BufferSize);
    }
    let slot = unsafe { first_free_slot() }.ok_or(ProviderError::CapabilityExhausted)?;
    let source = unsafe { core::slice::from_raw_parts(buffer.data, buffer.length) };
    let (resident, published) = unsafe { slot_bytes(slot) };
    resident.copy_from_slice(source);
    let descriptor = unsafe { provider_mut() }.open(
        resident,
        published,
        element_stride,
        logical_length,
        window_start,
        window_count,
        32u8,
        32u8,
    )?;
    unsafe {
        mark_slot(slot, true);
        let stored =
            ptr::addr_of_mut!(DESCRIPTORS).cast::<MaybeUninit<RegionDescriptor>>().add(slot);
        (*stored).write(descriptor);
        actus_buffer_drop(backing);
        Ok((*stored).as_mut_ptr())
    }
}

/// Reads one resident element into a target-owned Buffer and writes the
/// `Result[Int, RegionError]` into the caller's slot `result`. REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_read(
    result: *mut u8,
    region: *const u8,
    index: u64,
    destination: *mut ActusBuffer,
) {
    let outcome = unsafe { read_descriptor(region) }.and_then(|descriptor| {
        let destination = unsafe { destination.as_mut() }.ok_or(ProviderError::InvalidHandle)?;
        if destination.length > 0usize && destination.data.is_null() {
            return Err(ProviderError::InvalidHandle);
        }
        let bytes =
            unsafe { core::slice::from_raw_parts_mut(destination.data, destination.length) };
        unsafe { provider_mut() }.read(descriptor, index, bytes).map(|()| 0i32)
    });
    unsafe { write_int_result(result, outcome) };
}

/// Writes one resident element from a target-owned Buffer and writes the
/// `Result[Int, RegionError]` into the caller's slot `result`. REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_write(
    result: *mut u8,
    region: *mut u8,
    index: u64,
    source: *const ActusBuffer,
) {
    let outcome = unsafe { read_descriptor(region) }.and_then(|descriptor| {
        let source = unsafe { source.as_ref() }.ok_or(ProviderError::InvalidHandle)?;
        if source.length > 0usize && source.data.is_null() {
            return Err(ProviderError::InvalidHandle);
        }
        let bytes = unsafe { core::slice::from_raw_parts(source.data, source.length) };
        unsafe { provider_mut() }.write(descriptor, index, bytes)?;
        unsafe { write_descriptor(region, RegionDescriptor { dirty: 1u8, ..descriptor }) };
        Ok(0i32)
    });
    unsafe { write_int_result(result, outcome) };
}

/// Publishes the resident window and writes its publication generation, as a
/// `Result[u64, RegionError]`, into the caller's slot `result`. REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_publish(result: *mut u8, region: *mut u8) {
    let outcome = unsafe { read_descriptor(region) }.and_then(|descriptor| {
        let updated = unsafe { provider_mut() }.publish(descriptor)?;
        unsafe { write_descriptor(region, updated) };
        Ok(updated.generation)
    });
    unsafe { write_u64_result(result, outcome) };
}

/// Restores the published mirror into the resident window and writes the
/// `Result[Int, RegionError]` into the caller's slot `result`. REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_cancel(result: *mut u8, region: *mut u8) {
    let outcome = unsafe { read_descriptor(region) }.and_then(|descriptor| {
        let updated = unsafe { provider_mut() }.cancel(descriptor)?;
        unsafe { write_descriptor(region, updated) };
        Ok(0i32)
    });
    unsafe { write_int_result(result, outcome) };
}

/// Closes the provider capability while leaving descriptor cleanup to drop,
/// and writes the `Result[Int, RegionError]` into the caller's slot `result`.
/// REQ-FFI-0001
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_close(result: *mut u8, region: *mut u8) {
    let outcome = unsafe { read_descriptor(region) }.and_then(|descriptor| {
        unsafe { provider_mut() }.close(descriptor)?;
        let slot = (descriptor.handle as u32).wrapping_sub(1u32) as usize;
        if slot < TARGET_SLOTS {
            unsafe { mark_slot(slot, false) };
        }
        Ok(0i32)
    });
    unsafe { write_int_result(result, outcome) };
}

/// Performs idempotent cleanup for a compiler-generated region drop.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_region_drop(handle: u64) -> i32 {
    let result = unsafe { provider_mut() }.drop_handle(handle);
    let slot = (handle as u32).wrapping_sub(1u32) as usize;
    if slot < TARGET_SLOTS {
        unsafe { mark_slot(slot, false) };
    }
    if result.is_ok() { 0i32 } else { -1i32 }
}

const _: () = assert!(TARGET_WINDOW_BYTES == 1024usize);
const _: () = assert!(REGION_GENERATION_OFFSET == 40usize);
const _: () = assert!(REGION_DIRTY_OFFSET == 48usize);
