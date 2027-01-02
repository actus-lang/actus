// Shared lowering receives explicit compiler contracts from both backends.
#![allow(clippy::too_many_arguments)]

mod bodies;
mod declarations;
mod errors;
mod layout;
mod lowered_callees;
mod orchestration;
mod runtime_externals;
mod scalar_types;

pub(super) use super::{
    BackendContractError, BackendExternal, BackendFunction, BackendInstruction, BackendLayout,
    BackendLayoutProvider, BackendModule, BackendParameter, BackendPassingMode, BackendReturn,
    BackendReturnMode, BackendSignature, BackendSymbolBindings, BackendTargetContext,
    BackendUnsupportedOperation, BackendValueType, LARGE_AGGREGATE_THRESHOLD, SymbolIdentity,
    SymbolKind, lower_parameter, lower_return,
};
#[cfg(test)]
pub(super) use layout::ProgramLayouts;
#[cfg(test)]
pub(crate) use orchestration::lower_program_to_backend_module;
pub(crate) use orchestration::lower_program_to_backend_module_for_target_with_context;
pub use orchestration::{lower_scalar_program, lower_scalar_program_for_target};

#[cfg(test)]
mod tests;
