use super::super::contract::unsupported;
use super::super::{
    BackendBlock, BackendBlockId, BackendContractError, BackendExpressionProvider,
    BackendInstruction, BackendValueId, BodyLowering,
};
use crate::ast::{CaseMode, Expr, LiteralPattern, Pattern};
use crate::codegen::BackendValueType;
use crate::lexer::SourceSpan;

use super::context::{
    BoundCaseInput, CaseBodyInput, CaseBranchBlocks, CaseBranchInput, CaseBranchesInput,
    GuardedCaseInput,
};
use super::hoist::Hoister;
use super::nested::normalize_condition;
use super::returns::case_return_block;

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    pub(in crate::codegen::body) fn lower_case_return(
        &mut self,
        id: BackendBlockId,
        expression: &Expr,
        span: SourceSpan,
        instructions: Vec<BackendInstruction>,
    ) -> Result<BackendBlock, BackendContractError> {
        self.lower_case_control_flow(id, expression, span, None, instructions)
    }

    pub(in crate::codegen::body) fn lower_case_statement(
        &mut self,
        id: BackendBlockId,
        expression: &Expr,
        span: SourceSpan,
        continuation_id: BackendBlockId,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendBlock, BackendContractError> {
        self.lower_case_control_flow(
            id,
            expression,
            span,
            Some(continuation_id),
            std::mem::take(instructions),
        )
    }

    fn lower_case_control_flow(
        &mut self,
        id: BackendBlockId,
        expression: &Expr,
        span: SourceSpan,
        fallthrough: Option<BackendBlockId>,
        instructions: Vec<BackendInstruction>,
    ) -> Result<BackendBlock, BackendContractError> {
        let Expr::Case { mode, subject, branches, .. } = expression else {
            return Err(unsupported(span, "enum case expression expected"));
        };
        lower_case_branches(
            self,
            id,
            CaseBranchesInput { subject, branches, mode: *mode, span, fallthrough, instructions },
        )
    }
}

fn lower_case_branches<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    id: BackendBlockId,
    input: CaseBranchesInput<'_>,
) -> Result<BackendBlock, BackendContractError> {
    let CaseBranchesInput { subject, branches, mode, span, fallthrough, mut instructions } = input;
    let subject = lowering.provider.lower_expression(subject, &mut instructions)?;
    let initial_values = lowering.provider.snapshot_bindings();
    let mut current_id = id;
    let mut entry_instructions = None;
    for (index, branch) in branches.iter().enumerate() {
        let branch_blocks = lowering.prepare_case_branch(index, branches.len())?;
        let (following_id, else_block) = lower_case_branch(
            lowering,
            CaseBranchInput {
                subject,
                branch,
                blocks: branch_blocks,
                mode,
                span,
                fallthrough,
                preserve_loop_bindings: false,
            },
            &mut instructions,
        )?;
        lowering.reset_bindings(&initial_values);
        if let Some(following_id) = following_id {
            if entry_instructions.is_none() {
                entry_instructions = Some(std::mem::take(&mut instructions));
            } else {
                lowering.blocks.push(BackendBlock {
                    parameters: Vec::new(),
                    id: current_id,
                    instructions,
                });
                instructions = Vec::new();
            }
            current_id = following_id;
        } else {
            return lowering.finish_case_branch(
                id,
                current_id,
                else_block,
                span,
                instructions,
                entry_instructions,
            );
        }
    }
    Err(unsupported(span, "empty enum case"))
}

pub(super) fn lower_case_branch<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    input: CaseBranchInput<'_>,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(Option<BackendBlockId>, BackendBlockId), BackendContractError> {
    let CaseBranchInput {
        subject,
        branch,
        blocks: (matched_id, following_id, else_block),
        mode,
        span,
        fallthrough,
        preserve_loop_bindings,
    } = input;
    let matched = lower_case_condition(lowering, subject, branch, instructions)?;
    instructions.push(BackendInstruction::Branch {
        condition: matched,
        then_block: matched_id,
        else_block,
        then_arguments: Vec::new(),
        else_arguments: Vec::new(),
        span: branch.span,
    });
    let loop_bindings = lowering.snapshot_loop_bindings();
    lowering.insert_case_branch_body(CaseBodyInput {
        id: matched_id,
        branch,
        span,
        subject,
        mode,
        fallthrough,
        guard_failure: following_id.unwrap_or(else_block),
    })?;
    if !preserve_loop_bindings {
        lowering.restore_loop_bindings(loop_bindings);
    }
    Ok((following_id, else_block))
}

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    pub(super) fn prepare_case_branch(
        &mut self,
        index: usize,
        branch_count: usize,
    ) -> Result<CaseBranchBlocks, BackendContractError> {
        Ok(self.allocate_case_branch_blocks(index + 1 == branch_count))
    }

    fn finish_case_branch(
        &mut self,
        entry: BackendBlockId,
        current: BackendBlockId,
        else_block: BackendBlockId,
        span: SourceSpan,
        instructions: Vec<BackendInstruction>,
        entry_instructions: Option<Vec<BackendInstruction>>,
    ) -> Result<BackendBlock, BackendContractError> {
        self.blocks.push(BackendBlock {
            parameters: Vec::new(),
            id: else_block,
            instructions: vec![BackendInstruction::Trap {
                reason: "non-exhaustive enum case".to_owned(),
                span,
            }],
        });
        finish_case_blocks(self, entry, current, instructions, entry_instructions)
    }

    fn allocate_case_branch_blocks(&mut self, is_last: bool) -> CaseBranchBlocks {
        let matched_id = self.allocate_block();
        let following_id = (!is_last).then(|| self.allocate_block());
        let else_block = following_id.unwrap_or_else(|| self.allocate_block());
        (matched_id, following_id, else_block)
    }

    fn insert_case_branch_body(
        &mut self,
        input: CaseBodyInput<'_>,
    ) -> Result<(), BackendContractError> {
        let branch_block_start = self.blocks.len();
        let body = lower_case_branch_body(self, input)?;
        self.blocks.insert(branch_block_start, body);
        Ok(())
    }
}

fn finish_case_blocks<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    entry: BackendBlockId,
    current: BackendBlockId,
    instructions: Vec<BackendInstruction>,
    entry_instructions: Option<Vec<BackendInstruction>>,
) -> Result<BackendBlock, BackendContractError> {
    if let Some(entry_instructions) = entry_instructions {
        lowering.blocks.push(BackendBlock { parameters: Vec::new(), id: current, instructions });
        return Ok(BackendBlock {
            parameters: Vec::new(),
            id: entry,
            instructions: entry_instructions,
        });
    }
    Ok(BackendBlock { parameters: Vec::new(), id: current, instructions })
}
fn lower_case_branch_body<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    input: CaseBodyInput<'_>,
) -> Result<BackendBlock, BackendContractError> {
    let CaseBodyInput { id, branch, span, subject, mode, fallthrough, guard_failure } = input;
    lowering.provider.enter_scope(branch.span);
    lowering.open_scopes.push((branch.span, fallthrough));
    let result = lower_case_branch_scope(
        lowering,
        id,
        branch,
        (span, subject, mode),
        fallthrough,
        guard_failure,
    );
    lowering.open_scopes.pop();
    lowering.provider.exit_scope_without_cleanup()?;
    result
}

/// Lowers a case branch inside its scope. The branch's scope ends where its
/// body falls through to `fallthrough`, like a block's (ADR-0125).
fn lower_case_branch_scope<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    id: BackendBlockId,
    branch: &crate::ast::CaseBranch,
    (span, subject, mode): (SourceSpan, BackendValueId, CaseMode),
    fallthrough: Option<BackendBlockId>,
    guard_failure: BackendBlockId,
) -> Result<BackendBlock, BackendContractError> {
    let mut body_prefix = bind_case_payload(lowering, branch, subject, mode)?;
    let mut body = lower_bound_case_branch(
        lowering,
        BoundCaseInput { lowering: &mut body_prefix, id, branch, span, fallthrough, guard_failure },
    )?;
    if branch.guard.is_none() {
        body.instructions.splice(0..0, body_prefix);
    }
    Ok(body)
}

/// The name that each sub-pattern of `branch` binds, with the place of the payload slot that it
/// stands for among the slots that the variant declares.
/// REQ-CG-0057, REQ-CG-0096
pub(super) fn payload_bindings<'p>(
    provider: &impl BackendExpressionProvider,
    branch: &'p crate::ast::CaseBranch,
) -> Result<Vec<(&'p str, usize)>, BackendContractError> {
    let Pattern::Variant { payload, id, .. } = &branch.pattern else { return Ok(Vec::new()) };
    let slots = provider.recorded_slots(*id).ok_or_else(|| {
        unsupported(branch.span, "internal compiler error: no record says the slots of a pattern")
    })?;
    let written = crate::semantic::sub_patterns(payload);
    let names = written.iter().map(|item| item.binding.name.as_str());
    Ok(names.zip(slots.iter().copied()).collect())
}

fn bind_case_payload<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    branch: &crate::ast::CaseBranch,
    subject: BackendValueId,
    mode: CaseMode,
) -> Result<Vec<BackendInstruction>, BackendContractError> {
    let mut instructions = Vec::new();
    if matches!(branch.pattern, Pattern::Variant { .. }) {
        let bindings = payload_bindings(lowering.provider, branch)?;
        lowering.provider.bind_enum_variant_payload(
            subject,
            branch_variant(branch),
            &bindings,
            mode,
            branch.span,
            &mut instructions,
        )?;
        lowering.own_reassigned_payload(branch, mode, &mut instructions);
    }
    Ok(instructions)
}

fn lower_bound_case_branch<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    input: BoundCaseInput<'_>,
) -> Result<BackendBlock, BackendContractError> {
    let BoundCaseInput { lowering: body_prefix, id, branch, span, fallthrough, guard_failure } =
        input;
    if branch.guard.is_some() {
        return lower_guarded_case_branch(
            lowering,
            GuardedCaseInput {
                id,
                branch,
                span,
                fallthrough,
                guard_failure,
                guard_instructions: std::mem::take(body_prefix),
            },
        );
    }
    case_return_block(lowering, id, branch, span, fallthrough)
}

fn lower_guarded_case_branch<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    input: GuardedCaseInput<'_>,
) -> Result<BackendBlock, BackendContractError> {
    let GuardedCaseInput { id, branch, span, fallthrough, guard_failure, guard_instructions } =
        input;
    let guard = branch.guard.as_ref().expect("guarded case branch");
    let (tested, body_id) =
        lowering.lower_case_guard(id, guard, branch.span, guard_failure, guard_instructions)?;
    let body = case_return_block(lowering, body_id, branch, span, fallthrough)?;
    lowering.blocks.push(body);
    Ok(tested)
}

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    /// Lowers the guard of an arm in the arm's block `id`, after the payload
    /// was bound, like the condition of an `if`: the right operand of an `&&`
    /// or an `||` runs only when the left one does not decide. A guard that
    /// fails goes on to `guard_failure`, the next arm. Returns the block that
    /// ends with the test, and the id of the block where the arm's body starts.
    /// REQ-OWN-0012, BUG-0239
    pub(super) fn lower_case_guard(
        &mut self,
        id: BackendBlockId,
        guard: &Expr,
        span: SourceSpan,
        guard_failure: BackendBlockId,
        instructions: Vec<BackendInstruction>,
    ) -> Result<(BackendBlock, BackendBlockId), BackendContractError> {
        let body_id = self.allocate_block();
        let failure_id = self.allocate_block();
        let mut hoister = Hoister::new(&*self.provider, &mut self.node_ids);
        let guard = normalize_condition(guard, &mut hoister);
        let steps = hoister.owners;
        let mut tested = self.lower_arm_statements(id, &steps, instructions)?;
        self.lower_condition(&guard, body_id, failure_id, span, tested.instructions())?;
        self.blocks.push(BackendBlock {
            parameters: Vec::new(),
            id: failure_id,
            instructions: vec![BackendInstruction::Jump {
                target: guard_failure,
                arguments: Vec::new(),
                span,
            }],
        });
        Ok((tested.current, body_id))
    }
}

/// Whether the pattern of `branch` matches the subject of its `case`. A
/// wildcard matches every value wherever it stands: one that is not the last
/// arm has a guard, which the arm's body block decides (REQ-OWN-0012,
/// BUG-0240).
pub(in crate::codegen::body) fn lower_case_condition<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    subject: BackendValueId,
    branch: &crate::ast::CaseBranch,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    match &branch.pattern {
        Pattern::Variant { variant, .. } => lowering.provider.lower_enum_variant_condition_value(
            subject,
            variant,
            branch.span,
            instructions,
        ),
        Pattern::Wildcard { .. } => {
            let id = lowering.node_ids.fresh();
            let matched = Expr::BoolLiteral { value: true, span: branch.span, id };
            lowering.provider.lower_expression(&matched, instructions)
        }
        Pattern::Literal { value, .. } => {
            let subject_type = lowering.provider.value_type(subject);
            let place = (branch.span, lowering.node_ids.fresh());
            let expected = literal_case_expression(value, subject_type, place)?;
            let expected_value = lowering.provider.lower_expression(&expected, instructions)?;
            let condition = lowering.provider.allocate_value(BackendValueType::Bool);
            instructions.push(BackendInstruction::IntegerCompare {
                result: condition,
                operation: super::super::super::BackendIntegerCompareOp::Equals,
                left: subject,
                right: expected_value,
                signed: true,
                span: branch.span,
            });
            Ok(condition)
        }
    }
}

/// The literal of `pattern` as the expression that the subject is compared with, at `span`.
/// REQ-CG-0048: the expression is not written in the verb; `id` is an identity that follows
/// those of the verb.
fn literal_case_expression(
    pattern: &LiteralPattern,
    subject_type: Option<BackendValueType>,
    (span, id): (SourceSpan, crate::ast::NodeId),
) -> Result<Expr, BackendContractError> {
    match pattern {
        LiteralPattern::Bool(value) => Ok(Expr::BoolLiteral { value: *value, span, id }),
        LiteralPattern::Integer { value, .. } => {
            let Some(BackendValueType::Integer { signed, width }) = subject_type else {
                return Err(unsupported(span, "integer case pattern requires an integer subject"));
            };
            Ok(Expr::Integer {
                value: value.clone(),
                suffix: Some(integer_suffix(signed, width)),
                span,
                id,
            })
        }
    }
}

fn integer_suffix(signed: bool, width: u8) -> String {
    format!("{}{width}", if signed { 'i' } else { 'u' })
}

fn branch_variant(branch: &crate::ast::CaseBranch) -> &str {
    match &branch.pattern {
        Pattern::Variant { variant, .. } => variant,
        Pattern::Wildcard { .. } | Pattern::Literal { .. } => "_",
    }
}
