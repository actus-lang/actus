use std::io::Write;

use super::super::contract::{
    PRINT_FORMAT_MAX_BYTES, STRING_COPY_STATUS_CAPACITY, STRING_COPY_STATUS_INVALID_UTF8,
    STRING_STATUS_INVALID_UTF8, STRING_STATUS_NULL, STRING_STATUS_OUT_OF_BOUNDS,
};
use super::super::stream::write_buffer;
use super::super::types::{ActusBuffer, BufferHandle};

/// The process stdout, with a flush registered for process exit.
///
/// Rust flushes its stdout buffer only when a Rust `main` returns. An Actus
/// program's `main` returns straight to the C runtime, so output that does not
/// end in a newline would stay in the buffer and be lost. The first use
/// registers a flush that the C runtime runs when the process exits.
pub(in super::super) fn stdout() -> std::io::Stdout {
    static FLUSH_AT_EXIT: std::sync::Once = std::sync::Once::new();
    FLUSH_AT_EXIT.call_once(|| {
        unsafe extern "C" {
            fn atexit(callback: extern "C" fn()) -> i32;
        }
        extern "C" fn flush_stdout() {
            let _ = std::io::stdout().flush();
        }
        // SAFETY: `flush_stdout` is a plain function that lives for the whole
        // process; a failed registration only loses the final flush.
        unsafe {
            atexit(flush_stdout);
        }
    });
    std::io::stdout()
}

#[unsafe(no_mangle)]
pub extern "C" fn actus_print_int(value: i32) -> i32 {
    if writeln!(stdout(), "{value}").is_ok() { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn actus_print_int_stderr(value: i32) -> i32 {
    if writeln!(std::io::stderr(), "{value}").is_ok() { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn actus_print_i64(value: i64) -> i32 {
    if writeln!(stdout(), "{value}").is_ok() { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn actus_print_i64_stderr(value: i64) -> i32 {
    if writeln!(std::io::stderr(), "{value}").is_ok() { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn actus_print_u64(value: u64) -> i32 {
    if writeln!(stdout(), "{value}").is_ok() { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn actus_print_u64_stderr(value: u64) -> i32 {
    if writeln!(std::io::stderr(), "{value}").is_ok() { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn actus_print_bool(value: i32) -> i32 {
    let text = if value == 0 { "false" } else { "true" };
    if writeln!(stdout(), "{text}").is_ok() { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn actus_print_bool_stderr(value: i32) -> i32 {
    let text = if value == 0 { "false" } else { "true" };
    if writeln!(std::io::stderr(), "{text}").is_ok() { 0 } else { -1 }
}

/// Renders `value` into the one `{}` of the null-terminated `format` and writes it to stdout or
/// stderr, followed by a newline when `newline` is set (`println`) and without one when it is
/// not (`print`, REQ-STD-0010).
pub(super) unsafe fn write_format_value(
    format: *const u8,
    value: &str,
    stderr: bool,
    newline: bool,
) -> i32 {
    if format.is_null() {
        return -1;
    }
    let template = unsafe { std::ffi::CStr::from_ptr(format.cast()) }.to_string_lossy();
    if template.len() > PRINT_FORMAT_MAX_BYTES || template.matches("{}").count() != 1 {
        return -1;
    }
    let mut rendered = template.replace("{}", value);
    if newline {
        rendered.push('\n');
    }
    let result = if stderr {
        std::io::stderr().write_all(rendered.as_bytes())
    } else {
        stdout().write_all(rendered.as_bytes())
    };
    if result.is_ok() { 0 } else { -1 }
}

unsafe fn print_format_value(format: *const u8, value: &str, stderr: bool) -> i32 {
    unsafe { write_format_value(format, value, stderr, true) }
}

#[unsafe(no_mangle)]
/// Prints one integer into a bounded one-placeholder format string.
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
pub unsafe extern "C" fn actus_print_format_int(format: *const u8, value: i32) -> i32 {
    unsafe { print_format_value(format, &value.to_string(), false) }
}

#[unsafe(no_mangle)]
/// Prints one boolean into a bounded one-placeholder format string.
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
pub unsafe extern "C" fn actus_print_format_bool(format: *const u8, value: i32) -> i32 {
    let text = if value == 0 { "false" } else { "true" };
    unsafe { print_format_value(format, text, false) }
}

#[unsafe(no_mangle)]
/// Prints one integer into a bounded stderr format string.
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
pub unsafe extern "C" fn actus_print_format_int_stderr(format: *const u8, value: i32) -> i32 {
    unsafe { print_format_value(format, &value.to_string(), true) }
}

#[unsafe(no_mangle)]
/// Prints one boolean into a bounded stderr format string.
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
pub unsafe extern "C" fn actus_print_format_bool_stderr(format: *const u8, value: i32) -> i32 {
    let text = if value == 0 { "false" } else { "true" };
    unsafe { print_format_value(format, text, true) }
}

#[unsafe(no_mangle)]
/// Prints one `i64` into a bounded one-placeholder format string.
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
pub unsafe extern "C" fn actus_print_format_i64(format: *const u8, value: i64) -> i32 {
    unsafe { print_format_value(format, &value.to_string(), false) }
}

#[unsafe(no_mangle)]
/// Prints one `i64` into a bounded one-placeholder format string on stderr.
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
pub unsafe extern "C" fn actus_print_format_i64_stderr(format: *const u8, value: i64) -> i32 {
    unsafe { print_format_value(format, &value.to_string(), true) }
}

#[unsafe(no_mangle)]
/// Prints one `u64` into a bounded one-placeholder format string.
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
pub unsafe extern "C" fn actus_print_format_u64(format: *const u8, value: u64) -> i32 {
    unsafe { print_format_value(format, &value.to_string(), false) }
}

#[unsafe(no_mangle)]
/// Prints one `u64` into a bounded one-placeholder format string on stderr.
///
/// # Safety
///
/// `format` must be null or point to a valid null-terminated byte string.
pub unsafe extern "C" fn actus_print_format_u64_stderr(format: *const u8, value: u64) -> i32 {
    unsafe { print_format_value(format, &value.to_string(), true) }
}

/// Prints a null-terminated UTF-8 string followed by a newline.
///
/// # Safety
///
/// `value` must be null or point to a valid null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_print_string(value: *const u8) -> i32 {
    if value.is_null() {
        return 0;
    }
    let bytes = unsafe { std::ffi::CStr::from_ptr(value.cast()) }.to_bytes();
    if writeln!(stdout(), "{}", String::from_utf8_lossy(bytes)).is_err() {
        return -1;
    }
    i32::try_from(bytes.len()).unwrap_or(i32::MAX)
}

/// Prints a null-terminated UTF-8 string without appending a newline.
///
/// # Safety
///
/// `value` must be null or point to a valid null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_write_string_stdout(value: *const u8) -> i32 {
    if value.is_null() {
        return 0;
    }
    let bytes = unsafe { std::ffi::CStr::from_ptr(value.cast()) }.to_bytes();
    if stdout().write_all(bytes).is_ok() {
        i32::try_from(bytes.len()).unwrap_or(i32::MAX)
    } else {
        -1
    }
}

/// Returns the UTF-8 byte length of a borrowed, null-terminated string.
///
/// The bridge performs validation without allocating. It returns a
/// non-negative length on success, or one of the stable string status codes
/// for null and invalid input.
///
/// # Safety
///
/// `value` must be null or point to a readable, null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_string_length(value: *const u8) -> i32 {
    let bytes = match unsafe { checked_string_bytes(value) } {
        Ok(bytes) => bytes,
        Err(status) => return status,
    };
    i32::try_from(bytes.len()).unwrap_or(STRING_STATUS_OUT_OF_BOUNDS)
}

/// Returns one validated UTF-8 byte from a borrowed string without allocating.
///
/// # Safety
///
/// `value` must be null or point to a readable, null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_string_byte_at(value: *const u8, index: i32) -> i32 {
    let bytes = match unsafe { checked_string_bytes(value) } {
        Ok(bytes) => bytes,
        Err(status) => return status,
    };
    if index < 0 {
        return STRING_STATUS_OUT_OF_BOUNDS;
    }
    bytes.get(index as usize).copied().map(i32::from).unwrap_or(STRING_STATUS_OUT_OF_BOUNDS)
}

/// Appends validated String bytes to caller-owned storage without allocating.
///
/// # Safety
///
/// `value` must be null or point to a readable, null-terminated byte string;
/// `target` must be null or point to a live `ActusBuffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_string_copy_to_buffer(
    value: *const u8,
    target: BufferHandle,
) -> i32 {
    let bytes = match unsafe { checked_string_bytes(value) } {
        Ok(bytes) => bytes,
        Err(status) => {
            return match status {
                STRING_STATUS_INVALID_UTF8 => STRING_COPY_STATUS_INVALID_UTF8,
                _ => status,
            };
        }
    };
    let target = match unsafe { valid_target(target) } {
        Some(target) => target,
        None => return STRING_STATUS_NULL,
    };
    let remaining = match target.capacity.checked_sub(target.length) {
        Some(remaining) => remaining,
        None => return STRING_STATUS_NULL,
    };
    if bytes.len() > remaining || (!bytes.is_empty() && target.data.is_null()) {
        return STRING_COPY_STATUS_CAPACITY;
    }
    if !bytes.is_empty() {
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                target.data.add(target.length),
                bytes.len(),
            );
        }
        target.length += bytes.len();
    }
    i32::try_from(bytes.len()).unwrap_or(STRING_COPY_STATUS_CAPACITY)
}

unsafe fn valid_target<'a>(handle: BufferHandle) -> Option<&'a mut ActusBuffer> {
    if handle.is_null() {
        return None;
    }
    let target = unsafe { &mut *handle };
    if target.length > target.capacity || (target.length > 0 && target.data.is_null()) {
        return None;
    }
    Some(target)
}

unsafe fn checked_string_bytes<'a>(value: *const u8) -> Result<&'a [u8], i32> {
    if value.is_null() {
        return Err(STRING_STATUS_NULL);
    }
    let bytes = unsafe { std::ffi::CStr::from_ptr(value.cast()) }.to_bytes();
    std::str::from_utf8(bytes).map(|_| bytes).map_err(|_| STRING_STATUS_INVALID_UTF8)
}

/// Prints a null-terminated UTF-8 string to stderr followed by a newline.
///
/// # Safety
///
/// `value` must be null or point to a valid null-terminated byte string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn actus_print_string_stderr(value: *const u8) -> i32 {
    if value.is_null() {
        return 0;
    }
    let bytes = unsafe { std::ffi::CStr::from_ptr(value.cast()) }.to_bytes();
    eprintln!("{}", String::from_utf8_lossy(bytes));
    i32::try_from(bytes.len()).unwrap_or(i32::MAX)
}

#[unsafe(no_mangle)]
///
/// # Safety
///
/// `handle` must be null or point to a valid live buffer.
pub unsafe extern "C" fn actus_print_buffer_stdout(handle: BufferHandle) -> i32 {
    unsafe { write_buffer(handle, false, false) }
}

#[unsafe(no_mangle)]
///
/// # Safety
///
/// `handle` must be null or point to a valid live buffer.
pub unsafe extern "C" fn actus_print_buffer_stderr(handle: BufferHandle) -> i32 {
    unsafe { write_buffer(handle, true, false) }
}

#[unsafe(no_mangle)]
///
/// # Safety
///
/// `handle` must be null or point to a valid live buffer.
pub unsafe extern "C" fn actus_print_line_buffer_stdout(handle: BufferHandle) -> i32 {
    unsafe { write_buffer(handle, false, true) }
}

#[unsafe(no_mangle)]
///
/// # Safety
///
/// `handle` must be null or point to a valid live buffer.
pub unsafe extern "C" fn actus_print_line_buffer_stderr(handle: BufferHandle) -> i32 {
    unsafe { write_buffer(handle, true, true) }
}

/// Flushes stdout and returns zero on success or -1 on failure.
#[unsafe(no_mangle)]
pub extern "C" fn actus_flush_stdout() -> i32 {
    if stdout().flush().is_ok() { 0 } else { -1 }
}

/// Flushes stderr and returns zero on success or -1 on failure.
#[unsafe(no_mangle)]
pub extern "C" fn actus_flush_stderr() -> i32 {
    if std::io::stderr().flush().is_ok() { 0 } else { -1 }
}
