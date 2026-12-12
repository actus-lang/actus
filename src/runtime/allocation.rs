use std::mem::ManuallyDrop;

use super::contract::ABI_STATUS_FAILURE;
use super::types::{ActusBuffer, BufferHandle, restore_buffer};

/// Zeroed storage for a value that is too large for a frame. A program cannot
/// answer that there is none, so the process ends with a message instead of
/// writing the value to no address.
#[unsafe(no_mangle)]
pub extern "C" fn actus_aggregate_allocate(size: usize, alignment: usize) -> *mut u8 {
    let layout = std::alloc::Layout::from_size_align(size, alignment)
        .expect("a value has a size and an alignment that storage can have");
    let storage = unsafe { std::alloc::alloc_zeroed(layout) };
    if storage.is_null() {
        std::alloc::handle_alloc_error(layout);
    }
    storage
}

/// Releases storage returned by [`actus_aggregate_allocate`].
///
/// # Safety
///
/// `pointer` must be null or a live allocation returned by
/// [`actus_aggregate_allocate`] with the same `size` and `alignment`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_aggregate_drop(pointer: *mut u8, size: usize, alignment: usize) {
    if pointer.is_null() {
        return;
    }
    let Ok(layout) = std::alloc::Layout::from_size_align(size, alignment) else { return };
    unsafe { std::alloc::dealloc(pointer, layout) };
}

/// Overwrites owned secret storage through volatile byte stores.
///
/// # Safety
///
/// `pointer` must be null or point to at least `size` writable bytes for the
/// duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_secure_zero(pointer: *mut u8, size: usize) {
    if pointer.is_null() {
        return;
    }
    for offset in 0..size {
        unsafe { std::ptr::write_volatile(pointer.add(offset), 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// `length` bytes of the value zero; `None` when there is no storage for them.
fn zeroed_bytes(length: usize) -> Option<Vec<u8>> {
    if length == 0 {
        return Some(Vec::new());
    }
    let layout = std::alloc::Layout::array::<u8>(length).ok()?;
    let storage = unsafe { std::alloc::alloc_zeroed(layout) };
    (!storage.is_null()).then(|| unsafe { Vec::from_raw_parts(storage, length, length) })
}

/// A buffer of `length` bytes, each of them zero; null when there is no storage for it.
/// REQ-TYPE-0050
#[unsafe(no_mangle)]
pub extern "C" fn actus_buffer_allocate(length: usize) -> BufferHandle {
    let Some(data) = zeroed_bytes(length) else { return std::ptr::null_mut() };
    let data = ManuallyDrop::new(data);
    Box::into_raw(Box::new(ActusBuffer {
        data: data.as_ptr() as *mut u8,
        length: data.len(),
        capacity: data.capacity(),
    }))
}

pub(crate) unsafe fn take_buffer(handle: BufferHandle) -> Option<Vec<u8>> {
    if handle.is_null() {
        return None;
    }
    let buffer = unsafe { Box::from_raw(handle) };
    if buffer.length > buffer.capacity || (buffer.length > 0 && buffer.data.is_null()) {
        return None;
    }
    let data = unsafe { Vec::from_raw_parts(buffer.data, buffer.length, buffer.capacity) };
    Some(data)
}

/// Reserves reusable storage without changing the buffer length.
///
/// # Safety
///
/// `handle` must be null or a live buffer returned by
/// [`actus_buffer_allocate`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_buffer_reserve(
    handle: BufferHandle,
    requested_capacity: i32,
) -> i32 {
    if handle.is_null() || requested_capacity < 0 {
        return ABI_STATUS_FAILURE;
    }
    let buffer = unsafe { &mut *handle };
    let mut data = unsafe { Vec::from_raw_parts(buffer.data, buffer.length, buffer.capacity) };
    let requested = requested_capacity as usize;
    let result = if requested > data.capacity() {
        data.try_reserve_exact(requested - data.len()).map(|_| requested_capacity)
    } else {
        Ok(requested_capacity)
    };
    let status = result.unwrap_or(ABI_STATUS_FAILURE);
    restore_buffer(buffer, data);
    status
}

/// Reserves scratch storage for the standard stream-copy operation.
///
/// # Safety
///
/// `handle` must be null or a live buffer returned by [`actus_buffer_allocate`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_copy_buffer_reserve(
    handle: BufferHandle,
    requested_capacity: i32,
) -> i32 {
    unsafe { actus_buffer_reserve(handle, requested_capacity) }
}

/// Releases a buffer allocated by [`actus_buffer_allocate`].
///
/// # Safety
///
/// `handle` must be null or a live handle returned by
/// [`actus_buffer_allocate`] that has not already been released.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_buffer_drop(handle: BufferHandle) {
    if handle.is_null() {
        return;
    }
    let buffer = unsafe { Box::from_raw(handle) };
    if !buffer.data.is_null() {
        let _ = unsafe { Vec::from_raw_parts(buffer.data, buffer.length, buffer.capacity) };
    }
}

/// Replaces the destination buffer with the source buffer and leaves the source
/// in an empty moved-from state. The existing destination allocation is
/// released before the source allocation is transferred.
///
/// # Safety
///
/// Both handles must be distinct live buffers returned by
/// [`actus_buffer_allocate`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_buffer_move(
    destination_handle: BufferHandle,
    source_handle: BufferHandle,
) {
    if destination_handle.is_null()
        || source_handle.is_null()
        || destination_handle == source_handle
    {
        return;
    }
    let destination = unsafe { &mut *destination_handle };
    let source = unsafe { &mut *source_handle };
    if destination.length > destination.capacity
        || source.length > source.capacity
        || (destination.length > 0 && destination.data.is_null())
        || (source.length > 0 && source.data.is_null())
    {
        return;
    }
    let old_data = (!destination.data.is_null()).then(|| unsafe {
        Vec::from_raw_parts(destination.data, destination.length, destination.capacity)
    });
    let moved_data = if source.data.is_null() {
        Vec::new()
    } else {
        unsafe { Vec::from_raw_parts(source.data, source.length, source.capacity) }
    };
    drop(old_data);
    restore_buffer(destination, moved_data);
    source.data = std::ptr::null_mut();
    source.length = 0;
    source.capacity = 0;
}

/// Appends one byte to a live buffer.
///
/// # Safety
///
/// `handle` must be null or a live handle returned by
/// [`actus_buffer_allocate`] that has not already been released.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_buffer_append(handle: BufferHandle, byte: u8) -> bool {
    if handle.is_null() {
        return false;
    }
    let buffer = unsafe { &mut *handle };
    let mut data = unsafe { Vec::from_raw_parts(buffer.data, buffer.length, buffer.capacity) };
    if data.try_reserve(1).is_err() {
        restore_buffer(buffer, data);
        return false;
    }
    data.push(byte);
    restore_buffer(buffer, data);
    true
}

/// Returns the reserved capacity of a live buffer, or `-1` on invalid input.
///
/// # Safety
///
/// `handle` must be null or a live buffer returned by
/// [`actus_buffer_allocate`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_buffer_capacity(handle: BufferHandle) -> i32 {
    if handle.is_null() {
        return ABI_STATUS_FAILURE;
    }
    let buffer = unsafe { &*handle };
    i32::try_from(buffer.capacity).unwrap_or(ABI_STATUS_FAILURE)
}

/// Appends as many source bytes as fit in the target's existing capacity.
///
/// The function never reallocates. A non-negative return value is the number
/// of bytes appended; `-1` denotes invalid handles or an invalid buffer.
///
/// # Safety
///
/// Both handles must be distinct live buffers returned by
/// [`actus_buffer_allocate`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_buffer_append_buffer(
    target_handle: BufferHandle,
    source_handle: BufferHandle,
) -> i32 {
    if target_handle.is_null() || source_handle.is_null() || target_handle == source_handle {
        return ABI_STATUS_FAILURE;
    }
    let target = unsafe { &mut *target_handle };
    let source = unsafe { &*source_handle };
    if target.length > target.capacity
        || (target.length > 0 && target.data.is_null())
        || (source.length > 0 && source.data.is_null())
    {
        return ABI_STATUS_FAILURE;
    }
    let available = target.capacity - target.length;
    let count = available.min(source.length);
    if count == 0 {
        return 0;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(source.data, target.data.add(target.length), count);
    }
    target.length += count;
    i32::try_from(count).unwrap_or(ABI_STATUS_FAILURE)
}

/// Appends a bounded source range into existing target capacity.
///
/// The function never reallocates and returns the number of bytes appended.
/// A zero result means that the target is full; `-1` denotes invalid input.
///
/// # Safety
///
/// Both handles must be distinct live buffers returned by
/// [`actus_buffer_allocate`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_buffer_append_range(
    target_handle: BufferHandle,
    source_handle: BufferHandle,
    offset: i32,
    length: i32,
) -> i32 {
    if target_handle.is_null()
        || source_handle.is_null()
        || target_handle == source_handle
        || offset < 0
        || length < 0
    {
        return ABI_STATUS_FAILURE;
    }
    let target = unsafe { &mut *target_handle };
    let source = unsafe { &*source_handle };
    let offset = offset as usize;
    let requested = length as usize;
    if target.length > target.capacity
        || offset > source.length
        || (target.length > 0 && target.data.is_null())
        || (source.length > 0 && source.data.is_null())
    {
        return ABI_STATUS_FAILURE;
    }
    let source_end = offset.saturating_add(requested).min(source.length);
    let available = target.capacity - target.length;
    let count = available.min(source_end.saturating_sub(offset));
    if count == 0 {
        return 0;
    }
    append_range_bytes(target, source, offset, count)
}

fn append_range_bytes(
    target: &mut ActusBuffer,
    source: &ActusBuffer,
    offset: usize,
    count: usize,
) -> i32 {
    unsafe {
        std::ptr::copy_nonoverlapping(
            source.data.add(offset),
            target.data.add(target.length),
            count,
        );
    }
    target.length += count;
    i32::try_from(count).unwrap_or(ABI_STATUS_FAILURE)
}

/// Clears a buffer's logical contents while retaining its allocation.
///
/// # Safety
///
/// `handle` must be null or a live buffer returned by
/// [`actus_buffer_allocate`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_buffer_clear(handle: BufferHandle) -> i32 {
    if handle.is_null() {
        return ABI_STATUS_FAILURE;
    }
    let buffer = unsafe { &mut *handle };
    if buffer.length > 0 && buffer.data.is_null() {
        return ABI_STATUS_FAILURE;
    }
    let count = i32::try_from(buffer.length).unwrap_or(ABI_STATUS_FAILURE);
    if count < 0 {
        return ABI_STATUS_FAILURE;
    }
    buffer.length = 0;
    count
}
