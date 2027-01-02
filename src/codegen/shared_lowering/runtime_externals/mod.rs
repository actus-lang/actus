//! The external runtime symbols a lowered module declares.

mod buffer;
mod symbols;

pub(super) use buffer::append_buffer_runtime_externals;
pub(super) use symbols::{
    append_boxed_allocate_external, append_buffer_allocate_external, append_buffer_drop_external,
    append_console_externals, append_performance_externals, append_storage_externals,
    referenced_runtime_symbols,
};
