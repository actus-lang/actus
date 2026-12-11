/// Version of the C ABI exported by the hosted Actus runtime.
pub const RUNTIME_ABI_VERSION: u32 = 1;

/// Version of the fixed-width Region descriptor ABI.
pub const REGION_DESCRIPTOR_ABI_VERSION: u32 = 3;
/// Maximum hosted resident byte payload accepted by one Region range operation.
pub const REGION_MAX_BULK_BYTES: usize = 128 * 1024;
/// The core Region boundary has no implicit asynchronous provider queue.
pub const REGION_PROVIDER_QUEUE_CAPACITY: usize = 0;

/// Successful scalar C-ABI operation status.
pub const ABI_STATUS_SUCCESS: i32 = 0;

/// Failed scalar C-ABI operation status.
pub const ABI_STATUS_FAILURE: i32 = -1;

/// End-of-stream status returned by byte-oriented input bridges.
pub const ABI_STATUS_END_OF_STREAM: i32 = -2;

/// Failed opaque-handle C-ABI result.
pub const ABI_HANDLE_FAILURE: i64 = -1;

/// Maximum number of hosted process arguments exposed through std::process.
pub const PROCESS_MAX_ARGUMENTS: usize = 64;
/// Maximum UTF-8 byte length of one hosted process argument.
pub const PROCESS_MAX_ARGUMENT_BYTES: usize = 4096;
/// Process argument provider is unavailable or could not be read.
pub const PROCESS_STATUS_UNAVAILABLE: i32 = -1;
/// Requested process argument index is invalid.
pub const PROCESS_STATUS_INVALID_INDEX: i32 = -3;
/// A process argument is not valid UTF-8.
pub const PROCESS_STATUS_INVALID_ENCODING: i32 = -4;
/// The process supplied more arguments than the bounded API permits.
pub const PROCESS_STATUS_TOO_MANY_ARGUMENTS: i32 = -5;
/// The caller-owned destination cannot hold the argument.
pub const PROCESS_STATUS_BUFFER_TOO_SMALL: i32 = -6;
/// One process argument exceeds the bounded byte limit.
pub const PROCESS_STATUS_ARGUMENT_TOO_LARGE: i32 = -7;

/// Stable runtime symbol names used by native lowering.
pub const BUFFER_ALLOCATE_SYMBOL: &str = "actus_buffer_allocate";
pub const PROCESS_ARG_COUNT_SYMBOL: &str = "actus_process_arg_count";
/// Reports a failed runtime check of a hosted program and ends the process
/// (ADR-0117). Takes one null-terminated message; never returns.
pub const RUNTIME_CHECK_FAILED_SYMBOL: &str = "actus_runtime_check_failed";
pub const PROCESS_ARG_SYMBOL: &str = "actus_process_arg";
pub const BUFFER_DROP_SYMBOL: &str = "actus_buffer_drop";
/// Stable runtime symbol for ownership-preserving replacement of one Buffer handle.
pub const BUFFER_MOVE_SYMBOL: &str = "actus_buffer_move";
/// Stable runtime symbol used by compiler-generated Region cleanup.
pub const REGION_DROP_SYMBOL: &str = "actus_region_drop";
/// Stable runtime symbol for opening a bounded logical region.
pub const REGION_OPEN_SYMBOL: &str = "actus_region_open";
/// Stable runtime symbol for reading one resident region element.
pub const REGION_READ_SYMBOL: &str = "actus_region_read";
/// Stable runtime symbol for reading a bounded resident Region range.
pub const REGION_READ_RANGE_SYMBOL: &str = "actus_region_read_range";
/// Stable runtime symbol for writing one resident region element.
pub const REGION_WRITE_SYMBOL: &str = "actus_region_write";
/// Stable runtime symbol for writing a bounded resident Region range.
pub const REGION_WRITE_RANGE_SYMBOL: &str = "actus_region_write_range";
/// Stable runtime symbol for volatile reads from a bounded resident Region range.
pub const REGION_VOLATILE_READ_RANGE_SYMBOL: &str = "actus_region_volatile_read_range";
/// Stable runtime symbol for volatile writes to a bounded resident Region range.
pub const REGION_VOLATILE_WRITE_RANGE_SYMBOL: &str = "actus_region_volatile_write_range";
/// Stable runtime symbol for publishing a dirty resident region window.
pub const REGION_PUBLISH_SYMBOL: &str = "actus_region_publish";
/// Stable runtime symbol for cancelling dirty resident region bytes.
pub const REGION_CANCEL_SYMBOL: &str = "actus_region_cancel";
/// Stable runtime symbol for closing a region capability.
pub const REGION_CLOSE_SYMBOL: &str = "actus_region_close";
/// Stable runtime symbol for explicit resident-window replacement.
pub const REGION_REMAP_SYMBOL: &str = "actus_region_remap";
/// Stable runtime symbol for logical-length inspection.
pub const REGION_LOGICAL_LENGTH_SYMBOL: &str = "actus_region_logical_length";
/// Stable runtime symbol for resident-window start inspection.
pub const REGION_WINDOW_START_SYMBOL: &str = "actus_region_window_start";
/// Stable runtime symbol for resident-window count inspection.
pub const REGION_WINDOW_COUNT_SYMBOL: &str = "actus_region_window_count";
/// Stable runtime symbol for generation inspection.
pub const REGION_GENERATION_SYMBOL: &str = "actus_region_generation";
/// Stable runtime symbol for dirty-state inspection.
pub const REGION_DIRTY_SYMBOL: &str = "actus_region_dirty";
/// Stable runtime symbol for pinning a resident window against eviction.
pub const REGION_PIN_SYMBOL: &str = "actus_region_pin";
/// Stable runtime symbol for releasing a resident-window pin.
pub const REGION_UNPIN_SYMBOL: &str = "actus_region_unpin";
/// Stable runtime symbol for resident-window pin inspection.
pub const REGION_PINNED_SYMBOL: &str = "actus_region_pinned";
pub const BUFFER_APPEND_SYMBOL: &str = "actus_buffer_append";
pub const BUFFER_LENGTH_SYMBOL: &str = "actus_buffer_length";
/// Stable runtime symbol for checked borrowed-buffer byte access.
pub const BUFFER_BYTE_AT_SYMBOL: &str = "actus_buffer_byte_at";
/// Stable runtime symbol that builds the header of a buffer view in a slot of
/// the caller's frame (ADR-0146): `(view, buffer, start, length) -> i32`, the
/// view's length on success and `-1` when the range lies outside the buffer.
pub const BUFFER_VIEW_SYMBOL: &str = "actus_buffer_view";
/// Stable runtime symbol for checked mutable-buffer byte access.
pub const BUFFER_BYTE_SET_SYMBOL: &str = "actus_buffer_byte_set";
/// Stable runtime symbol for allocation-free CRC32 over a validated buffer range.
pub const BUFFER_CRC32_SYMBOL: &str = "actus_buffer_crc32";
pub const BUFFER_CRC32_MATCHES_SYMBOL: &str = "actus_buffer_crc32_matches";
pub const BUFFER_VALIDATE_FIXED_FRAME_SYMBOL: &str = "actus_buffer_validate_fixed_frame";
pub const PRINT_INT_SYMBOL: &str = "actus_print_int";
/// Stable runtime symbol printing a signed 64-bit integer as a decimal line.
pub const PRINT_I64_SYMBOL: &str = "actus_print_i64";
/// Stable runtime symbol printing an unsigned 64-bit integer as a decimal line.
pub const PRINT_U64_SYMBOL: &str = "actus_print_u64";
pub const PRINT_BOOL_SYMBOL: &str = "actus_print_bool";
pub const PRINT_STRING_SYMBOL: &str = "actus_print_string";
pub const WRITE_STRING_STDOUT_SYMBOL: &str = "actus_write_string_stdout";
/// Stable runtime symbol writing a string to stderr with no newline (`eprint(string:)`).
pub const WRITE_STRING_STDERR_SYMBOL: &str = "actus_write_string_stderr";
/// Stable runtime symbols writing a signed 64-bit integer with no newline (`print(int:)`).
pub const WRITE_I64_SYMBOL: &str = "actus_write_i64";
/// Standard-error form of [`WRITE_I64_SYMBOL`].
pub const WRITE_I64_STDERR_SYMBOL: &str = "actus_write_i64_stderr";
/// Stable runtime symbol writing an unsigned 64-bit integer with no newline.
pub const WRITE_U64_SYMBOL: &str = "actus_write_u64";
/// Standard-error form of [`WRITE_U64_SYMBOL`].
pub const WRITE_U64_STDERR_SYMBOL: &str = "actus_write_u64_stderr";
/// Stable runtime symbol writing a boolean with no newline (`print(bool:)`).
pub const WRITE_BOOL_SYMBOL: &str = "actus_write_bool";
/// Standard-error form of [`WRITE_BOOL_SYMBOL`].
pub const WRITE_BOOL_STDERR_SYMBOL: &str = "actus_write_bool_stderr";
/// Formatted write of a signed 64-bit integer with no newline (`print(format:, int:)`).
pub const WRITE_FORMAT_I64_SYMBOL: &str = "actus_write_format_i64";
/// Standard-error form of [`WRITE_FORMAT_I64_SYMBOL`].
pub const WRITE_FORMAT_I64_STDERR_SYMBOL: &str = "actus_write_format_i64_stderr";
/// Formatted write of an unsigned 64-bit integer with no newline.
pub const WRITE_FORMAT_U64_SYMBOL: &str = "actus_write_format_u64";
/// Standard-error form of [`WRITE_FORMAT_U64_SYMBOL`].
pub const WRITE_FORMAT_U64_STDERR_SYMBOL: &str = "actus_write_format_u64_stderr";
/// Formatted write of a boolean with no newline (`print(format:, bool:)`).
pub const WRITE_FORMAT_BOOL_SYMBOL: &str = "actus_write_format_bool";
/// Standard-error form of [`WRITE_FORMAT_BOOL_SYMBOL`].
pub const WRITE_FORMAT_BOOL_STDERR_SYMBOL: &str = "actus_write_format_bool_stderr";
/// Stable runtime symbol for checked UTF-8 byte-length inspection.
pub const STRING_LENGTH_SYMBOL: &str = "actus_string_length";
/// Stable runtime symbol for checked UTF-8 byte inspection.
pub const STRING_BYTE_AT_SYMBOL: &str = "actus_string_byte_at";
/// String pointer was null at the ABI boundary.
pub const STRING_STATUS_NULL: i32 = -1;
/// String bytes were not valid UTF-8.
pub const STRING_STATUS_INVALID_UTF8: i32 = -2;
/// The requested byte index was outside the validated string.
pub const STRING_STATUS_OUT_OF_BOUNDS: i32 = -3;
/// Destination storage did not have enough remaining capacity.
pub const STRING_COPY_STATUS_CAPACITY: i32 = -2;
/// Source string bytes were not valid UTF-8.
pub const STRING_COPY_STATUS_INVALID_UTF8: i32 = -3;
pub const PRINT_INT_STDERR_SYMBOL: &str = "actus_print_int_stderr";
/// Standard-error form of [`PRINT_I64_SYMBOL`].
pub const PRINT_I64_STDERR_SYMBOL: &str = "actus_print_i64_stderr";
/// Standard-error form of [`PRINT_U64_SYMBOL`].
pub const PRINT_U64_STDERR_SYMBOL: &str = "actus_print_u64_stderr";
pub const PRINT_BOOL_STDERR_SYMBOL: &str = "actus_print_bool_stderr";
pub const PRINT_FORMAT_INT_SYMBOL: &str = "actus_print_format_int";
pub const PRINT_FORMAT_BOOL_SYMBOL: &str = "actus_print_format_bool";
pub const PRINT_FORMAT_INT_STDERR_SYMBOL: &str = "actus_print_format_int_stderr";
pub const PRINT_FORMAT_BOOL_STDERR_SYMBOL: &str = "actus_print_format_bool_stderr";
/// Formatted print of a signed 64-bit integer.
pub const PRINT_FORMAT_I64_SYMBOL: &str = "actus_print_format_i64";
/// Formatted print of an unsigned 64-bit integer.
pub const PRINT_FORMAT_U64_SYMBOL: &str = "actus_print_format_u64";
/// Standard-error form of [`PRINT_FORMAT_I64_SYMBOL`].
pub const PRINT_FORMAT_I64_STDERR_SYMBOL: &str = "actus_print_format_i64_stderr";
/// Standard-error form of [`PRINT_FORMAT_U64_SYMBOL`].
pub const PRINT_FORMAT_U64_STDERR_SYMBOL: &str = "actus_print_format_u64_stderr";
pub const PRINT_FORMAT_MAX_BYTES: usize = 4096;
pub const PRINT_STRING_STDERR_SYMBOL: &str = "actus_print_string_stderr";
pub const PRINT_BUFFER_STDOUT_SYMBOL: &str = "actus_print_buffer_stdout";
pub const PRINT_BUFFER_STDERR_SYMBOL: &str = "actus_print_buffer_stderr";
pub const FLUSH_STDOUT_SYMBOL: &str = "actus_flush_stdout";
pub const FLUSH_STDERR_SYMBOL: &str = "actus_flush_stderr";
pub const PRINT_LINE_BUFFER_STDOUT_SYMBOL: &str = "actus_print_line_buffer_stdout";
pub const PRINT_LINE_BUFFER_STDERR_SYMBOL: &str = "actus_print_line_buffer_stderr";
pub const READ_STDIN_LINE_SYMBOL: &str = "actus_read_stdin_line";
pub const READ_BYTE_SYMBOL: &str = "actus_read_byte";
pub const WRITE_BUFFER_STDOUT_SYMBOL: &str = "actus_write_buffer_stdout";
pub const BUFFER_RESERVE_SYMBOL: &str = "actus_buffer_reserve";
pub const BUFFERED_WRITE_STDOUT_SYMBOL: &str = "actus_buffered_write_stdout";
pub const FLUSH_BUFFERED_STDOUT_SYMBOL: &str = "actus_flush_buffered_stdout";
/// Stable runtime symbols used for compiler-managed large aggregate storage.
pub const AGGREGATE_ALLOCATE_SYMBOL: &str = "actus_aggregate_allocate";
pub const AGGREGATE_DROP_SYMBOL: &str = "actus_aggregate_drop";
/// Stable runtime symbols of the block that a box owns (ADR-0147).
pub const BOXED_ALLOCATE_SYMBOL: &str = "actus_boxed_allocate";
pub const BOXED_DROP_SYMBOL: &str = "actus_boxed_drop";
/// Stable runtime symbol used by compiler-generated zero_on_drop cleanup.
pub const SECURE_ZERO_SYMBOL: &str = "actus_secure_zero";
/// Stable hosted runtime symbol for monotonic nanosecond reads.
pub const MONOTONIC_NANOS_SYMBOL: &str = "actus_monotonic_nanos";
/// Stable hosted runtime symbol for scheduler-aware monotonic sleeping.
pub const SLEEP_NANOS_SYMBOL: &str = "actus_sleep_nanos";
/// Stable runtime symbol used by a target provider to enter a restricted
/// execution context for blocking operations.
pub const SLEEP_CONTEXT_ENTER_SYMBOL: &str = "actus_sleep_context_enter";
/// Stable runtime symbol used by a target provider to leave a restricted
/// execution context for blocking operations.
pub const SLEEP_CONTEXT_EXIT_SYMBOL: &str = "actus_sleep_context_exit";
/// Execution-context flag indicating interrupt context.
pub const SLEEP_CONTEXT_INTERRUPT: u32 = 1;
/// Execution-context flag indicating a critical section.
pub const SLEEP_CONTEXT_CRITICAL_SECTION: u32 = 2;

/// Runtime operations are explicit capabilities rather than implicit compiler
/// services. Freestanding targets may provide none of these capabilities.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeCapability {
    Buffer,
    Stdout,
}

/// Returns whether a scalar status is a non-negative byte count or position.
pub const fn is_successful_count(status: i32) -> bool {
    status >= ABI_STATUS_SUCCESS
}
