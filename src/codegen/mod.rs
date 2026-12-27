mod abi;
mod backend;
mod body;
mod constants;
mod contract;
#[cfg(feature = "cranelift")]
pub mod cranelift;
mod generic;
mod linker;
#[cfg(feature = "llvm")]
pub mod llvm;
mod model;
mod result_constructors;
mod select_safe;
mod serialization;
mod shared_lowering;
mod signature;
mod symbols;

pub use abi::{
    BackendAggregateFragment, BackendAggregateLocation, BackendDirectAggregateAbi,
    BackendEnumLayout, LARGE_AGGREGATE_THRESHOLD,
};
pub use backend::{BackendKind, BackendTargetError};
pub use body::{
    BackendBodyProvider, BackendExpressionProvider, lower_verb_body,
    lower_verb_body_with_expressions,
};
pub(crate) use contract::reject_float_ir;
pub use contract::{
    BackendAbiError, BackendAggregateField, BackendBlock, BackendBlockId, BackendBlockParameter,
    BackendCaseMode, BackendCleanupAction, BackendCleanupArgument, BackendCleanupBridge,
    BackendCleanupBridgeDescriptor, BackendCleanupField, BackendCleanupOperand,
    BackendCleanupOrigin, BackendCleanupPlan, BackendCleanupProvider,
    BackendCleanupResolvedDescriptor, BackendCleanupResult, BackendContractError,
    BackendEdgeArgument, BackendEmitError, BackendExternal, BackendFailure, BackendFunction,
    BackendInstruction, BackendIntegerBinaryOp, BackendIntegerCompareOp, BackendIntegerUnaryOp,
    BackendLayout, BackendModule, BackendParameter, BackendPassingMode, BackendReturn,
    BackendReturnMode, BackendTargetContext, BackendUnsupportedOperation, BackendValueId,
    BackendValueType, RuntimeCheckReporting, lower_semantic_cleanup,
    lower_semantic_cleanup_with_provider, returned_block_action, runtime_check,
    validate_edge_arguments,
};

pub use linker::{LinkerPlan, NativeLinkError, link_object, link_objects};
pub use model::{
    LoweredCleanupInstruction, LoweredCleanupPlan, LoweredLoopUnwindPlan, LoweredUnwindPlan,
    lower_cleanup_plans, lower_loop_unwind_plans, lower_return_unwind_plans,
};
#[cfg(test)]
pub(crate) use shared_lowering::lower_program_to_backend_module;
pub(crate) use shared_lowering::lower_program_to_backend_module_for_target_with_context;
#[doc(hidden)]
pub use shared_lowering::{lower_scalar_program, lower_scalar_program_for_target};
pub(crate) use signature::lower_verb_with_expressions_as;
pub use signature::{
    BackendEnumPayloadField, BackendFieldLayout, BackendLayoutProvider, BackendPackedFieldLayout,
    BackendSignature, lower_verb, lower_verb_signature, lower_verb_with_cleanup,
    lower_verb_with_expressions,
};
pub(crate) use signature::{is_one_address, lower_parameter, lower_return};
pub use symbols::{BackendSymbolBindings, SymbolError, SymbolIdentity, SymbolKind, SymbolRegistry};
pub(crate) use symbols::{canonical_slot_order, vtable_symbol};

pub(crate) use generic::expand_generic_instances;
pub(crate) use generic::specialize_program;
pub(crate) use generic::specialized_symbol_bindings;
pub(crate) use result_constructors::normalize_program;
