mod arrays;
mod conditional;
mod packed;
mod storage;

pub(super) use storage::{emit_aggregate_field_store, emit_aggregate_instruction, frame_slot};
