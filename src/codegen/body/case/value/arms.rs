//! The arms of a `case` value: the payload an arm binds, its guard, and the
//! value it hands to the merge block (ADR-0133).

use super::super::super::contract::unsupported;
use super::super::super::statement_blocks::OpenBlock;
use super::super::super::{
    BackendBlock, BackendBlockId, BackendContractError, BackendExpressionProvider,
    BackendInstruction, BackendValueId, BodyLowering,
};
use crate::ast::{Block, CaseBody, Expr, Pattern, Stmt};
use crate::lexer::SourceSpan;

/// One arm of a `case` value: the block where it starts, once its pattern
/// matched, and the block its guard sends control to when it fails.
pub(super) struct CaseValueArm<'a> {
    pub(super) id: BackendBlockId,
    pub(super) branch: &'a crate::ast::CaseBranch,
    pub(super) mode: crate::ast::CaseMode,
    pub(super) subject: BackendValueId,
    pub(super) guard_failure: BackendBlockId,
}

enum CaseBlockValue {
    Value(BackendValueId),
    Diverged,
}

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    pub(super) fn lower_case_value_branch(
        &mut self,
        arm: CaseValueArm<'_>,
        span: SourceSpan,
    ) -> Result<
        (BackendBlock, Option<(BackendBlockId, super::super::super::BackendValueId)>),
        BackendContractError,
    > {
        let branch = arm.branch;
        self.provider.enter_scope(branch.span);
        let mut instructions = Vec::new();
        let id = self.enter_case_value_arm(&arm, &mut instructions)?;
        let (mut current, mut parameters) = (id, Vec::new());
        let value = match &branch.body {
            CaseBody::Expression(expression) => {
                let value = self.provider.lower_expression(expression, &mut instructions)?;
                self.provider.take_moved_value(expression, value, span, &mut instructions)?
            }
            CaseBody::Block(block) => {
                // A `?` statement of the arm splits it (bug #130): the arm
                // continues, and hands its value over, in its last block.
                let entry = std::mem::take(&mut instructions);
                let (value, tail) = self.lower_case_value_block(id, branch, block, span, entry)?;
                let CaseBlockValue::Value(value) = value else {
                    return Ok((tail.current, None));
                };
                let block = tail.current;
                (current, parameters, instructions) =
                    (block.id, block.parameters, block.instructions);
                value
            }
        };
        // The arm hands its value to the merge block here, which ends its scope.
        self.provider.emit_scope_end(branch.span, &mut instructions);
        self.provider.exit_scope(branch.span, &mut instructions)?;
        self.provider.value_type(value).ok_or_else(|| unsupported(span, "case branch type"))?;
        Ok((BackendBlock { parameters, id: current, instructions }, Some((current, value))))
    }

    /// Binds the payload of the arm's pattern in its block and, for a guarded
    /// arm, lowers the guard there. Returns the block where the arm's body
    /// starts; `instructions` then holds what that block begins with.
    fn enter_case_value_arm(
        &mut self,
        arm: &CaseValueArm<'_>,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendBlockId, BackendContractError> {
        let branch = arm.branch;
        if let Pattern::Variant { variant, payload, .. } = &branch.pattern {
            self.provider.bind_enum_variant_payload(
                arm.subject,
                variant,
                Some(payload),
                arm.mode,
                branch.span,
                instructions,
            )?;
            self.own_reassigned_payload(branch, arm.mode, instructions);
        }
        let Some(guard) = &branch.guard else { return Ok(arm.id) };
        let guard_instructions = std::mem::take(instructions);
        let (tested, body_id) = self.lower_case_guard(
            arm.id,
            guard,
            branch.span,
            arm.guard_failure,
            guard_instructions,
        )?;
        self.blocks.push(tested);
        Ok(body_id)
    }

    /// Lowers the block arm of a `case` value: its statements, then its
    /// value, or, for an arm that leaves with `return`, `break` or `continue`,
    /// its statements only, as an arm that hands no value to the merge.
    /// REQ-CG-0048: a tail `if` read as the value of the arm is the same node.
    /// REQ-CG-0011, BUG-0226
    fn lower_case_value_block(
        &mut self,
        id: BackendBlockId,
        branch: &crate::ast::CaseBranch,
        block: &Block,
        span: SourceSpan,
        instructions: Vec<BackendInstruction>,
    ) -> Result<(CaseBlockValue, OpenBlock), BackendContractError> {
        let Some(last) = block.statements.last() else {
            return Err(unsupported(span, "case value block is empty"));
        };
        if block.always_leaves() {
            let mut tail = self.lower_arm_statements(id, &block.statements, instructions)?;
            self.provider.exit_scope(branch.span, tail.instructions())?;
            return Ok((CaseBlockValue::Diverged, tail));
        }
        let prefix = &block.statements[..block.statements.len() - 1];
        let mut tail = self.lower_arm_statements(id, prefix, instructions)?;
        if tail.is_left() {
            self.provider.exit_scope(branch.span, tail.instructions())?;
            return Ok((CaseBlockValue::Diverged, tail));
        }
        let expression = match last {
            Stmt::Expression { expression, .. } => expression.clone(),
            Stmt::If { condition, then_branch, else_branch, span: if_span, id } => Expr::If {
                condition: Box::new(condition.clone()),
                then_branch: then_branch.clone(),
                else_branch: else_branch.clone(),
                span: *if_span,
                id: *id,
            },
            _ => return Err(unsupported(span, "case value block requires a tail expression")),
        };
        let value = self.provider.lower_expression(&expression, tail.instructions())?;
        let value =
            self.provider.take_moved_value(&expression, value, span, tail.instructions())?;
        Ok((CaseBlockValue::Value(value), tail))
    }
}
