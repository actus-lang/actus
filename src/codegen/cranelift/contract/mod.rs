mod address_options;
mod aggregate;
mod arrays;
mod control_flow;
mod declarations;
mod dispatch;
mod dynamic;
mod emission;
mod functions;
mod packed;
mod returns;
mod scalar;

pub(crate) use declarations::{parameter_types, scalar_type};
pub use emission::{emit_contract_module_object, emit_contract_module_object_with_local_symbols};
