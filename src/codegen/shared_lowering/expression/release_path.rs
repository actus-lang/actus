//! The way from an owner's value to the part that one step of its release
//! addresses (ADR-0125, ADR-0147): the variant tests of the enums on the way,
//! and the blocks of the boxes on the way.

use crate::codegen::{
    BackendExpressionProvider, BackendInstruction, BackendIntegerCompareOp, BackendLayout,
    BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::exits::{CleanupGuard, CleanupHop};
use super::SharedExpressionProvider;

/// The walk of one step: the address its operand is relative to, and the
/// condition under which the step runs.
pub(super) struct ReleasePath {
    base: BackendValueId,
    condition: Option<BackendValueId>,
    /// Whether `base` is an address only when `condition` holds: the block of
    /// a box that a variant owns. Reading through it is under the condition.
    conditional_base: bool,
    span: SourceSpan,
}

impl ReleasePath {
    pub(super) fn new(
        value: BackendValueId,
        condition: Option<BackendValueId>,
        span: SourceSpan,
    ) -> Self {
        Self { base: value, condition, conditional_base: false, span }
    }

    /// The address the operand of the step is relative to.
    pub(super) fn base(&self) -> BackendValueId {
        self.base
    }

    /// The condition of the step; `None` when it always runs.
    pub(super) fn condition(&self) -> Option<BackendValueId> {
        self.condition
    }

    pub(super) fn follow(
        &mut self,
        provider: &mut SharedExpressionProvider<'_>,
        path: &[CleanupHop],
        instructions: &mut Vec<BackendInstruction>,
    ) {
        for hop in path {
            match hop {
                CleanupHop::Variant(guard) => {
                    self.test_variant(provider, guard, instructions);
                }
                CleanupHop::Block { owner, offset, pointer } => {
                    let ty = BackendValueType::Pointer;
                    let block = self.load(provider, *owner, (*offset, *pointer), ty, instructions);
                    self.conditional_base = self.condition.is_some();
                    self.base = block;
                }
            }
        }
    }

    /// Loads the part of `layout` at `offset` in the value of `owner`.
    /// REQ-CG-0046: a block that a variant owns is read only under the test of that variant.
    fn load(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        owner: BackendLayout,
        (offset, field_layout): (u32, BackendLayout),
        ty: BackendValueType,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BackendValueId {
        let result = provider.allocate_value(ty);
        let (base, span) = (self.base, self.span);
        instructions.push(match self.condition.filter(|_| self.conditional_base) {
            Some(condition) => BackendInstruction::AggregateFieldLoadWhen {
                result,
                condition,
                base,
                offset,
                field_layout,
                ty,
                span,
            },
            None => BackendInstruction::AggregateFieldLoad {
                result,
                base,
                aggregate_layout: owner,
                offset,
                field_layout,
                ty,
                span,
            },
        });
        result
    }

    /// Adds the test of one variant tag to the condition: the rest of the way
    /// is taken only when the tag selects the variant.
    fn test_variant(
        &mut self,
        provider: &mut SharedExpressionProvider<'_>,
        guard: &CleanupGuard,
        instructions: &mut Vec<BackendInstruction>,
    ) {
        let span = self.span;
        let ty = BackendValueType::Integer { signed: false, width: guard.size * 8 };
        let size = u32::from(guard.size);
        let layout = BackendLayout { size, alignment: size };
        let tag = self.load(provider, guard.owner, (guard.offset, layout), ty, instructions);
        let expected = provider.allocate_value(ty);
        let value = u64::from(guard.discriminant);
        instructions.push(BackendInstruction::Constant { result: expected, ty, value, span });
        let matched = provider.allocate_value(BackendValueType::Bool);
        instructions.push(BackendInstruction::IntegerCompare {
            result: matched,
            operation: BackendIntegerCompareOp::Equals,
            left: tag,
            right: expected,
            signed: false,
            span,
        });
        self.condition = Some(match self.condition {
            None => matched,
            Some(previous) => {
                let both = provider.allocate_value(BackendValueType::Bool);
                instructions.push(BackendInstruction::ScalarSelect {
                    result: both,
                    condition: previous,
                    then_value: matched,
                    else_value: previous,
                    ty: BackendValueType::Bool,
                    span,
                });
                both
            }
        });
    }
}
