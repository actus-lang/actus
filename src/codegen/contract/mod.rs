mod checks;
mod errors;
mod flow;
mod inputs;
mod instruction;
mod integer_bounds;
mod types;
mod validation;

pub use super::backend::BackendIntegerBinaryOp;
pub use super::backend::BackendIntegerCompareOp;
pub use super::backend::BackendIntegerUnaryOp;
pub use checks::{RuntimeCheckReporting, runtime_check};
pub use errors::{BackendContractError, BackendTargetContext, BackendUnsupportedOperation};
pub use flow::{BackendBlockParameter, BackendEdgeArgument, validate_edge_arguments};
pub use instruction::BackendInstruction;
pub(in crate::codegen) use integer_bounds::{CastLimits, LiteralNumber};
pub(crate) use types::reject_float_ir;
pub(super) use types::validate_value_type;
pub use types::{
    BackendAbiError, BackendBlock, BackendBlockId, BackendEmitError, BackendExternal,
    BackendFunction, BackendLayout, BackendModule, BackendParameter, BackendPassingMode,
    BackendReturn, BackendReturnMode, BackendValueId, BackendValueType,
};
