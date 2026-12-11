//! The arms of a `case` value: the payload an arm binds, its guard, and the
//! value it hands to the merge block (ADR-0133).

use super::super::super::contract::unsupported;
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
                    return Ok((tail.into_block(), None));
                };
                (current, parameters, instructions) = (tail.id, tail.parameters, tail.instructions);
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
        self.lower_case_value_guard(
            arm.id,
            guard,
            branch.span,
            arm.guard_failure,
            guard_instructions,
        )
    }

    /// REQ-OWN-0012, BUG-0239: the guard of an arm of a `case` value decides
    /// whether the arm is taken, as it does for a `case` statement. It is
    /// evaluated in the arm's block `id`, after the payload is bound, so it may
    /// read the arm's bindings; when it fails, control goes to `guard_failure`,
    /// the next arm, and the arm's value is never computed. Returns the block
    /// where the arm's body starts.
    fn lower_case_value_guard(
        &mut self,
        id: BackendBlockId,
        guard: &Expr,
        span: SourceSpan,
        guard_failure: BackendBlockId,
        mut instructions: Vec<BackendInstruction>,
    ) -> Result<BackendBlockId, BackendContractError> {
        let body_id = self.allocate_block();
        let failure_id = self.allocate_block();
        let condition = self.provider.lower_expression(guard, &mut instructions)?;
        instructions.push(BackendInstruction::Branch {
            condition,
            then_block: body_id,
            else_block: failure_id,
            then_arguments: Vec::new(),
            else_arguments: Vec::new(),
            span,
        });
        self.blocks.push(BackendBlock { parameters: Vec::new(), id, instructions });
        self.blocks.push(BackendBlock {
            parameters: Vec::new(),
            id: failure_id,
            instructions: vec![BackendInstruction::Jump {
                target: guard_failure,
                arguments: Vec::new(),
                span,
            }],
        });
        Ok(body_id)
    }

    /// Lowers the block arm of a `case` value: its statements, then its
    /// value, or, for an arm that leaves with `return`, `break` or `continue`,
    /// its statements only, as an arm that hands no value to the merge.
    /// REQ-CG-0011, BUG-0226
    fn lower_case_value_block(
        &mut self,
        id: BackendBlockId,
        branch: &crate::ast::CaseBranch,
        block: &Block,
        span: SourceSpan,
        instructions: Vec<BackendInstruction>,
    ) -> Result<(CaseBlockValue, super::super::super::arm_tries::ArmTail), BackendContractError>
    {
        let Some(last) = block.statements.last() else {
            return Err(unsupported(span, "case value block is empty"));
        };
        if super::super::super::value::arm_leaves(block) {
            let mut tail =
                self.lower_arm_statements(id, &block.statements, branch.span, instructions)?;
            self.provider.exit_scope(branch.span, &mut tail.instructions)?;
            return Ok((CaseBlockValue::Diverged, tail));
        }
        let prefix = &block.statements[..block.statements.len() - 1];
        let mut tail = self.lower_arm_statements(id, prefix, branch.span, instructions)?;
        if tail.diverged {
            return Err(unsupported(span, "case value block returns before its value"));
        }
        let expression = match last {
            Stmt::Expression { expression, .. } => expression.clone(),
            Stmt::If { condition, then_branch, else_branch, span: if_span } => Expr::If {
                condition: Box::new(condition.clone()),
                then_branch: then_branch.clone(),
                else_branch: else_branch.clone(),
                span: *if_span,
            },
            _ => return Err(unsupported(span, "case value block requires a tail expression")),
        };
        let value = self.provider.lower_expression(&expression, &mut tail.instructions)?;
        let value =
            self.provider.take_moved_value(&expression, value, span, &mut tail.instructions)?;
        Ok((CaseBlockValue::Value(value), tail))
    }
}
