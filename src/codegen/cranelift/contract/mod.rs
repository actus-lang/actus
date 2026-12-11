mod aggregate;
mod arena;
mod arrays;
mod cleanup;
mod conditional;
mod control_flow;
mod declarations;
mod dispatch;
mod dynamic;
mod emission;
mod enums;
mod functions;
mod packed;
mod release_elements;
mod returns;
mod scalar;

pub(crate) use declarations::{parameter_types, scalar_type};
pub use emission::{emit_contract_module_object, emit_contract_module_object_with_local_symbols};
