//! Native runtime boundary for typed volatile reads.

use std::ptr;

use super::result_slot::{
    RESULT_U64_LAYOUT, RESULT_WORD_LAYOUT, RuntimeResultLayout, write_err, write_ok, write_ok_unit,
};

const DESCRIPTOR_MAGIC: u32 = 0x4156_4F4C;

/// Native descriptor supplied by a trusted platform provider.
///
/// The pointer crossing the Actus boundary is opaque. The provider owns the
/// descriptor and the addressed object; Actus can only borrow it for reads.
#[repr(C)]
pub struct VolatileAddressDescriptor {
    pub magic: u32,
    pub address: *const u8,
    pub byte_length: usize,
    pub alignment: usize,
    pub target_size: usize,
    pub target_alignment: usize,
    pub writable: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum VolatileReadError {
    InvalidDescriptor,
    NullAddress,
    OffsetOverflow,
    OutOfBounds,
    Misaligned,
    TypeMismatch,
    UnsupportedWidth,
}

fn error_code(error: VolatileReadError) -> u32 {
    match error {
        VolatileReadError::InvalidDescriptor => 0,
        VolatileReadError::NullAddress => 1,
        VolatileReadError::OffsetOverflow => 2,
        VolatileReadError::OutOfBounds => 3,
        VolatileReadError::Misaligned => 4,
        VolatileReadError::TypeMismatch => 5,
        VolatileReadError::UnsupportedWidth => 6,
    }
}

fn error_result(result: *mut u8, layout: RuntimeResultLayout, error: VolatileReadError) {
    write_err(result, layout, error_code(error));
}

fn validate(
    descriptor: *const VolatileAddressDescriptor,
    offset: u64,
    width: usize,
    target_size: u64,
    target_alignment: u64,
    require_write: bool,
) -> Result<*const u8, VolatileReadError> {
    let descriptor = unsafe { descriptor.as_ref() }.ok_or(VolatileReadError::InvalidDescriptor)?;
    if descriptor.magic != DESCRIPTOR_MAGIC {
        return Err(VolatileReadError::InvalidDescriptor);
    }
    if descriptor.address.is_null() {
        return Err(VolatileReadError::NullAddress);
    }
    let target_size = usize::try_from(target_size).map_err(|_| VolatileReadError::TypeMismatch)?;
    let target_alignment =
        usize::try_from(target_alignment).map_err(|_| VolatileReadError::TypeMismatch)?;
    if descriptor.target_size != target_size || descriptor.target_alignment != target_alignment {
        return Err(VolatileReadError::TypeMismatch);
    }
    if require_write && descriptor.writable == 0 {
        return Err(VolatileReadError::InvalidDescriptor);
    }
    if descriptor.alignment == 0 || !descriptor.alignment.is_power_of_two() {
        return Err(VolatileReadError::InvalidDescriptor);
    }
    if descriptor.target_alignment == 0
        || !descriptor.target_alignment.is_power_of_two()
        || descriptor.alignment < descriptor.target_alignment
        || !(descriptor.address as usize).is_multiple_of(descriptor.alignment)
    {
        return Err(VolatileReadError::InvalidDescriptor);
    }
    let offset = usize::try_from(offset).map_err(|_| VolatileReadError::OffsetOverflow)?;
    let end = offset.checked_add(width).ok_or(VolatileReadError::OffsetOverflow)?;
    if end > descriptor.byte_length {
        return Err(VolatileReadError::OutOfBounds);
    }
    let address = (descriptor.address as usize)
        .checked_add(offset)
        .ok_or(VolatileReadError::OffsetOverflow)?;
    if width == 0
        || target_alignment == 0
        || address % width != 0
        || address % target_alignment != 0
    {
        return Err(VolatileReadError::Misaligned);
    }
    Ok(address as *const u8)
}

/// Loads one value of `width` bytes and writes the `Result[uN, VolatileError]`
/// into the caller's slot `result`: the loaded value in its own width, or the
/// error.
///
/// REQ-FFI-0001
fn read<T: Copy>(
    result: *mut u8,
    (descriptor, offset): (*const VolatileAddressDescriptor, u64),
    (target_size, target_alignment): (u64, u64),
    width: usize,
    load: unsafe fn(*const T) -> T,
) {
    let layout = if width == 8 { RESULT_U64_LAYOUT } else { RESULT_WORD_LAYOUT };
    let address = match validate(descriptor, offset, width, target_size, target_alignment, false) {
        Ok(address) => address,
        Err(error) => return error_result(result, layout, error),
    };
    if !matches!(width, 1 | 2 | 4 | 8) || width != std::mem::size_of::<T>() {
        return error_result(result, layout, VolatileReadError::UnsupportedWidth);
    }
    let value = unsafe { load(address.cast::<T>()) };
    write_ok(result, layout, value);
}

/// Stores one value of `width` bytes and writes the `Result[Void,
/// VolatileError]` into the caller's slot `result`.
///
/// REQ-FFI-0001
fn write<T: Copy>(
    result: *mut u8,
    (descriptor, offset): (*const VolatileAddressDescriptor, u64),
    (target_size, target_alignment): (u64, u64),
    width: usize,
    (value, store): (T, unsafe fn(*mut T, T)),
) {
    let address = match validate(descriptor, offset, width, target_size, target_alignment, true) {
        Ok(address) => address,
        Err(error) => return error_result(result, RESULT_WORD_LAYOUT, error),
    };
    unsafe { store(address.cast_mut().cast::<T>(), value) };
    write_ok_unit(result);
}

/// Performs one checked volatile `u8` load.
///
/// # Safety
///
/// `result` must point to a writable slot of the `Result[uN, VolatileError]`
/// layout. `descriptor` must be a live provider-owned descriptor. The function
/// does not trust the pointer and validates its marker and layout before
/// loading.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_volatile_read_u8(
    result: *mut u8,
    descriptor: *const VolatileAddressDescriptor,
    offset: u64,
    target_size: u64,
    target_alignment: u64,
) {
    read(result, (descriptor, offset), (target_size, target_alignment), 1, ptr::read_volatile::<u8>)
}

/// Performs one checked volatile `u16` load.
///
/// # Safety
///
/// `result` must point to a writable slot of the `Result[uN, VolatileError]`
/// layout. `descriptor` must be a live provider-owned descriptor. The function
/// does not trust the pointer and validates its marker and layout before
/// loading.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_volatile_read_u16(
    result: *mut u8,
    descriptor: *const VolatileAddressDescriptor,
    offset: u64,
    target_size: u64,
    target_alignment: u64,
) {
    read(
        result,
        (descriptor, offset),
        (target_size, target_alignment),
        2,
        ptr::read_volatile::<u16>,
    )
}

/// Performs one checked volatile `u32` load.
///
/// # Safety
///
/// `result` must point to a writable slot of the `Result[uN, VolatileError]`
/// layout. `descriptor` must be a live provider-owned descriptor. The function
/// does not trust the pointer and validates its marker and layout before
/// loading.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_volatile_read_u32(
    result: *mut u8,
    descriptor: *const VolatileAddressDescriptor,
    offset: u64,
    target_size: u64,
    target_alignment: u64,
) {
    read(
        result,
        (descriptor, offset),
        (target_size, target_alignment),
        4,
        ptr::read_volatile::<u32>,
    )
}

/// Performs one checked volatile `u64` load.
///
/// # Safety
///
/// `result` must point to a writable slot of the `Result[uN, VolatileError]`
/// layout. `descriptor` must be a live provider-owned descriptor. The function
/// does not trust the pointer and validates its marker and layout before
/// loading.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_volatile_read_u64(
    result: *mut u8,
    descriptor: *const VolatileAddressDescriptor,
    offset: u64,
    target_size: u64,
    target_alignment: u64,
) {
    read(
        result,
        (descriptor, offset),
        (target_size, target_alignment),
        8,
        ptr::read_volatile::<u64>,
    )
}

/// Performs one checked volatile `u8` store.
///
/// # Safety
///
/// `result` must point to a writable slot of the `Result[Void, VolatileError]`
/// layout. `descriptor` must be a live provider-owned writable descriptor. The
/// function validates its marker, permission, and layout before storing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_volatile_write_u8(
    result: *mut u8,
    descriptor: *const VolatileAddressDescriptor,
    offset: u64,
    target_size: u64,
    target_alignment: u64,
    value: u8,
) {
    write(
        result,
        (descriptor, offset),
        (target_size, target_alignment),
        1,
        (value, ptr::write_volatile::<u8>),
    )
}

/// Performs one checked volatile `u16` store.
///
/// # Safety
///
/// `result` must point to a writable slot of the `Result[Void, VolatileError]`
/// layout. `descriptor` must be a live provider-owned writable descriptor. The
/// function validates its marker, permission, and layout before storing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_volatile_write_u16(
    result: *mut u8,
    descriptor: *const VolatileAddressDescriptor,
    offset: u64,
    target_size: u64,
    target_alignment: u64,
    value: u16,
) {
    write(
        result,
        (descriptor, offset),
        (target_size, target_alignment),
        2,
        (value, ptr::write_volatile::<u16>),
    )
}

/// Performs one checked volatile `u32` store.
///
/// # Safety
///
/// `result` must point to a writable slot of the `Result[Void, VolatileError]`
/// layout. `descriptor` must be a live provider-owned writable descriptor. The
/// function validates its marker, permission, and layout before storing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_volatile_write_u32(
    result: *mut u8,
    descriptor: *const VolatileAddressDescriptor,
    offset: u64,
    target_size: u64,
    target_alignment: u64,
    value: u32,
) {
    write(
        result,
        (descriptor, offset),
        (target_size, target_alignment),
        4,
        (value, ptr::write_volatile::<u32>),
    )
}

/// Performs one checked volatile `u64` store.
///
/// # Safety
///
/// `result` must point to a writable slot of the `Result[Void, VolatileError]`
/// layout. `descriptor` must be a live provider-owned writable descriptor. The
/// function validates its marker, permission, and layout before storing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_volatile_write_u64(
    result: *mut u8,
    descriptor: *const VolatileAddressDescriptor,
    offset: u64,
    target_size: u64,
    target_alignment: u64,
    value: u64,
) {
    write(
        result,
        (descriptor, offset),
        (target_size, target_alignment),
        8,
        (value, ptr::write_volatile::<u64>),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[repr(C)]
    struct Registers {
        status: u32,
        data: u32,
    }

    /// A caller's slot of the `Result[u32 | Void, VolatileError]` layout, filled
    /// with a pattern that no bridge writes: the tag and the payload word.
    fn word_slot() -> [u32; 2] {
        [u32::MAX; 2]
    }

    fn slot_pointer(slot: &mut [u32; 2]) -> *mut u8 {
        slot.as_mut_ptr().cast()
    }

    #[test]
    fn validates_descriptor_and_reads_volatile_word() {
        let registers = Registers { status: 0x1122_3344, data: 0x5566_7788 };
        let descriptor = VolatileAddressDescriptor {
            magic: DESCRIPTOR_MAGIC,
            address: (&registers as *const Registers).cast(),
            byte_length: std::mem::size_of::<Registers>(),
            alignment: std::mem::align_of::<Registers>(),
            target_size: std::mem::size_of::<Registers>(),
            target_alignment: std::mem::align_of::<Registers>(),
            writable: 0,
        };
        let mut result = word_slot();
        unsafe {
            actus_volatile_read_u32(
                slot_pointer(&mut result),
                &descriptor,
                4,
                std::mem::size_of::<Registers>() as u64,
                std::mem::align_of::<Registers>() as u64,
            )
        };
        assert_eq!(result[0], 0);
        assert_eq!(result[1], 0x5566_7788);
    }

    #[test]
    fn rejects_out_of_bounds_and_misaligned_reads() {
        let value = 1u32;
        let descriptor = VolatileAddressDescriptor {
            magic: DESCRIPTOR_MAGIC,
            address: (&value as *const u32).cast(),
            byte_length: 8,
            alignment: 4,
            target_size: 4,
            target_alignment: 4,
            writable: 0,
        };
        let mut out_of_bounds = word_slot();
        let mut misaligned = word_slot();
        unsafe { actus_volatile_read_u32(slot_pointer(&mut out_of_bounds), &descriptor, 8, 4, 4) };
        unsafe { actus_volatile_read_u32(slot_pointer(&mut misaligned), &descriptor, 1, 4, 4) };
        assert_eq!(out_of_bounds[0], 1);
        assert_eq!(misaligned[0], 1);
        assert_eq!(out_of_bounds[1], 3);
        assert_eq!(misaligned[1], 4);
    }

    #[test]
    fn writable_descriptor_allows_store_and_read_only_descriptor_rejects_it() {
        let mut value = 1u32;
        let descriptor = VolatileAddressDescriptor {
            magic: DESCRIPTOR_MAGIC,
            address: (&mut value as *mut u32).cast(),
            byte_length: std::mem::size_of::<u32>(),
            alignment: std::mem::align_of::<u32>(),
            target_size: std::mem::size_of::<u32>(),
            target_alignment: std::mem::align_of::<u32>(),
            writable: 1,
        };
        let mut result = word_slot();
        unsafe { actus_volatile_write_u32(slot_pointer(&mut result), &descriptor, 0, 4, 4, 9) };
        assert_eq!(result[0], 0);
        assert_eq!(value, 9);

        let read_only = VolatileAddressDescriptor { writable: 0, ..descriptor };
        let mut rejected = word_slot();
        unsafe { actus_volatile_write_u32(slot_pointer(&mut rejected), &read_only, 0, 4, 4, 10) };
        assert_eq!(rejected[0], 1);
        assert_eq!(value, 9);
        assert_eq!(rejected[1], 0);
    }

    #[test]
    fn secure_zero_overwrites_the_complete_owned_storage() {
        let mut secret = [0xA5u8; 32];
        unsafe { crate::runtime::actus_secure_zero(secret.as_mut_ptr(), secret.len()) };
        assert_eq!(secret, [0u8; 32]);
    }
}
