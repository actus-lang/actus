//! Console output: the `print` family and the `write` family.

mod print;
mod write;

pub(super) use print::stdout;
pub use print::{
    actus_flush_stderr, actus_flush_stdout, actus_print_bool, actus_print_bool_stderr,
    actus_print_buffer_stderr, actus_print_buffer_stdout, actus_print_format_bool,
    actus_print_format_bool_stderr, actus_print_format_i64, actus_print_format_i64_stderr,
    actus_print_format_int, actus_print_format_int_stderr, actus_print_format_u64,
    actus_print_format_u64_stderr, actus_print_i64, actus_print_i64_stderr, actus_print_int,
    actus_print_int_stderr, actus_print_line_buffer_stderr, actus_print_line_buffer_stdout,
    actus_print_string, actus_print_string_stderr, actus_print_u64, actus_print_u64_stderr,
    actus_string_byte_at, actus_string_copy_to_buffer, actus_string_length,
    actus_write_string_stdout,
};
pub use write::{
    actus_write_bool, actus_write_bool_stderr, actus_write_format_bool,
    actus_write_format_bool_stderr, actus_write_format_i64, actus_write_format_i64_stderr,
    actus_write_format_u64, actus_write_format_u64_stderr, actus_write_i64, actus_write_i64_stderr,
    actus_write_string_stderr, actus_write_u64, actus_write_u64_stderr,
};
