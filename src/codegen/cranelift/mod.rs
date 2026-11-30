pub(super) mod aggregate;
mod checks;
pub(super) mod contract;
mod isa;
mod numeric;
pub(super) mod object;

pub(super) use isa::build_isa_with_optimization;

pub use contract::{emit_contract_module_object, emit_contract_module_object_with_local_symbols};
