mod aggregate;
mod arena;
mod arithmetic;
mod array_ops;
mod buffer;
mod calls;
mod case;
mod cast;
pub(in crate::codegen::shared_lowering) mod cleanup;
mod compare;
mod dispatch;
mod heap_blocks;
mod layout;
mod literals;
mod lowering;
mod model;
mod packed;
mod parameter_state;
mod raw_slice;
mod state;

pub(super) use lowering::lower_unit_call;
pub(crate) use model::SharedExpressionProvider;

#[cfg(test)]
mod tests;
