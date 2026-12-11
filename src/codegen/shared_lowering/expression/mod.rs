mod aggregate;
mod arena;
mod arithmetic;
mod array_ops;
mod boxed;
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
mod observed_blocks;
mod packed;
mod parameter_state;
mod raw_slice;
mod release_path;
mod state;

pub(super) use lowering::lower_unit_call;
pub(crate) use model::SharedExpressionProvider;
pub(super) use observed_blocks::own_observed_block;

#[cfg(test)]
mod tests;
