//! Console writes without a line ending (ADR-0084, REQ-STD-0010): the runtime symbols that
//! `print` and `eprint` call for the labels `string`, `int`, `byte`, `bool` and `format`. Each
//! writes exactly the bytes of its value. The symbols of `println` and `eprintln` stay in
//! `console.rs` and write the same bytes followed by a newline.

use std::io::Write;

use super::console::{stdout, write_format_value};

/// Writes `bytes` to stdout or stderr with no newline; returns 0, or -1 when the write fails.
fn write_bytes(bytes: &[u8], stderr: bool) -> i32 {
    let result =
        if stderr { std::io::stderr().write_all(bytes) } else { stdout().write_all(bytes) };
    if result.is_ok() { 0 } else { -1 }
}

/// REQ-STD-0010: writes the decimal digits of a signed integer to stdout, with no newline.
#[unsafe(no_mangle)]
pub extern "C" fn actus_write_i64(value: i64) -> i32 {
    write_bytes(value.to_string().as_bytes(), false)
}

/// REQ-STD-0010: writes the decimal digits of a signed integer to stderr, with no newline.
#[unsafe(no_mangle)]
pub extern "C" fn actus_write_i64_stderr(value: i64) -> i32 {
    write_bytes(value.to_string().as_bytes(), true)
}

/// REQ-STD-0010: writes the decimal digits of an unsigned integer to stdout, with no newline.
#[unsafe(no_mangle)]
pub extern "C" fn actus_write_u64(value: u64) -> i32 {
    write_bytes(value.to_string().as_bytes(), false)
}

/// REQ-STD-0010: writes the decimal digits of an unsigned integer to stderr, with no newline.
#[unsafe(no_mangle)]
pub extern "C" fn actus_write_u64_stderr(value: u64) -> i32 {
    write_bytes(value.to_string().as_bytes(), true)
}

/// REQ-STD-0010: writes `true` or `false` to stdout, with no newline.
#[unsafe(no_mangle)]
pub extern "C" fn actus_write_bool(value: i32) -> i32 {
    write_bytes(if value == 0 { b"false" } else { b"true" }, false)
}

/// REQ-STD-0010: writes `true` or `false` to stderr, with no newline.
#[unsafe(no_mangle)]
pub extern "C" fn actus_write_bool_stderr(value: i32) -> i32 {
    write_bytes(if value == 0 { b"false" } else { b"true" }, true)
}

/// REQ-STD-0010: writes a null-terminated string to stderr, with no newline. A null pointer
/// writes nothing. Returns the number of bytes written, or -1 when the write fails.
///
/// # Safety
///
/// `value` must be null or point to a valid null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_write_string_stderr(value: *const u8) -> i32 {
    if value.is_null() {
        return 0;
    }
    let bytes = unsafe { std::ffi::CStr::from_ptr(value.cast()) }.to_bytes();
    match write_bytes(bytes, true) {
        0 => i32::try_from(bytes.len()).unwrap_or(i32::MAX),
        failure => failure,
    }
}

/// REQ-STD-0010: writes a one-placeholder format with an `i64` value to stdout, with no newline.
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_write_format_i64(format: *const u8, value: i64) -> i32 {
    unsafe { write_format_value(format, &value.to_string(), false, false) }
}

/// REQ-STD-0010: the stderr form of [`actus_write_format_i64`].
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_write_format_i64_stderr(format: *const u8, value: i64) -> i32 {
    unsafe { write_format_value(format, &value.to_string(), true, false) }
}

/// REQ-STD-0010: writes a one-placeholder format with a `u64` value to stdout, with no newline.
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_write_format_u64(format: *const u8, value: u64) -> i32 {
    unsafe { write_format_value(format, &value.to_string(), false, false) }
}

/// REQ-STD-0010: the stderr form of [`actus_write_format_u64`].
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_write_format_u64_stderr(format: *const u8, value: u64) -> i32 {
    unsafe { write_format_value(format, &value.to_string(), true, false) }
}

/// REQ-STD-0010: writes a one-placeholder format with a boolean to stdout, with no newline.
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_write_format_bool(format: *const u8, value: i32) -> i32 {
    let text = if value == 0 { "false" } else { "true" };
    unsafe { write_format_value(format, text, false, false) }
}

/// REQ-STD-0010: the stderr form of [`actus_write_format_bool`].
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_write_format_bool_stderr(format: *const u8, value: i32) -> i32 {
    let text = if value == 0 { "false" } else { "true" };
    unsafe { write_format_value(format, text, true, false) }
}
