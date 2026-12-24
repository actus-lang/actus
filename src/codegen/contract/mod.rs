mod checks;
mod cleanup;
mod dominance;
mod dominators;
mod errors;
mod flow;
mod inputs;
mod instruction;
mod integer_bounds;
mod semantic_cleanup;
mod types;
mod validation;

use super::abi::BackendEnumLayout;

pub use super::backend::BackendIntegerBinaryOp;
pub use super::backend::BackendIntegerCompareOp;
pub use super::backend::BackendIntegerUnaryOp;
pub use checks::{RuntimeCheckReporting, runtime_check};
pub use cleanup::{
    BackendCleanupArgument, BackendCleanupBridge, BackendCleanupBridgeDescriptor,
    BackendCleanupField, BackendCleanupOperand, BackendCleanupProvider,
    BackendCleanupResolvedDescriptor, BackendCleanupResult, returned_block_action,
};
pub use errors::{BackendContractError, BackendTargetContext, BackendUnsupportedOperation};
pub use flow::{BackendBlockParameter, BackendEdgeArgument, validate_edge_arguments};
pub use instruction::{BackendAggregateField, BackendInstruction};
pub(in crate::codegen) use integer_bounds::{CastLimits, LiteralNumber};
pub use semantic_cleanup::lower_semantic_cleanup_with_provider;
pub(crate) use types::reject_float_ir;
pub(super) use types::validate_value_type;
pub use types::{
    BackendAbiError, BackendBlock, BackendBlockId, BackendCaseMode, BackendCleanupAction,
    BackendCleanupOrigin, BackendCleanupPlan, BackendEmitError, BackendExternal, BackendFailure,
    BackendFunction, BackendLayout, BackendModule, BackendParameter, BackendPassingMode,
    BackendReturn, BackendReturnMode, BackendValueId, BackendValueType, lower_semantic_cleanup,
};
