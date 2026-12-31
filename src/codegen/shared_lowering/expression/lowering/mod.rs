use super::super::super::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendIntegerBinaryOp,
    BackendIntegerUnaryOp, BackendValueId, BackendValueType,
};
use super::super::errors::{expression_span, unsupported};
use super::SharedExpressionProvider;
use super::{aggregate, calls, case, cleanup, dispatch, heap_blocks, state};
use crate::ast::{CaseMode, Expr, NodeId, UnaryOp};
use crate::lexer::SourceSpan;
use crate::semantic::LoopExitKind;
use std::collections::BTreeMap;

mod inherent;
mod provider;
