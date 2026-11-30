use super::contract::unsupported;
use super::loops::CarriedBinding;
use super::value_state::{ArmState, state_arguments};
use super::{
    BackendBlock, BackendBlockId, BackendBlockParameter, BackendContractError, BackendEdgeArgument,
    BackendInstruction, BackendValueId, BodyLowering,
};
use crate::ast::{Block, Expr, IfBranch, Stmt};
use crate::codegen::BackendValueType;
use crate::lexer::SourceSpan;

type IfArm = (BackendBlock, BackendValueId, ArmState);

struct IfOwnerInput<'a> {
    id: BackendBlockId,
    block: &'a Block,
    index: usize,
    name: &'a str,
    declared_type: Option<&'a str>,
    span: SourceSpan,
    fallthrough: Option<BackendBlockId>,
    merge_id: BackendBlockId,
    instructions: Vec<BackendInstruction>,
    /// Each branch block with the value it produces and the state it leaves
    /// the carried scalars in, in source order.
    arms: Vec<IfArm>,
    /// The scalars declared outside that a branch writes (REQ-CG-0010).
    carried: Vec<CarriedBinding>,
    /// The condition blocks of `else if` arms, which produce no value.
    tests: Vec<BackendBlock>,
}

impl<P: super::BackendExpressionProvider> BodyLowering<'_, P> {
    /// Lowers `erg name = if ..` with real branches, and merges the state
    /// that the taken branch leaves the scalars it writes in.
    /// REQ-CG-0009, REQ-CG-0010
    pub(super) fn lower_if_owner_statement(
        &mut self,
        id: BackendBlockId,
        block: &Block,
        index: usize,
        statement: &Stmt,
        fallthrough: Option<BackendBlockId>,
        mut instructions: Vec<BackendInstruction>,
    ) -> Result<BackendBlock, BackendContractError> {
        let Stmt::OwnerDecl { name, ty, initializer: expression, span, .. } = statement else {
            unreachable!()
        };
        let Expr::If { condition, then_branch, else_branch, .. } = expression else {
            return Err(unsupported(*span, "value-producing if expression expected"));
        };
        let condition = self.provider.lower_expression(condition, &mut instructions)?;
        let merge_id = self.allocate_block();
        let then_id = self.allocate_block();
        let else_id = self.allocate_block();
        append_if_owner_branch(&mut instructions, condition, then_id, else_id, *span);
        let carried = self.if_value_carried(then_branch, else_branch.as_ref());
        let mut arms = vec![self.lower_if_arm(then_id, then_branch, *span, &carried)?];
        let mut tests = Vec::new();
        let returning_else = self.lower_owner_else(
            else_id,
            else_branch.as_ref(),
            *span,
            &carried,
            (&mut arms, &mut tests),
        )?;
        let input = IfOwnerInput {
            id,
            block,
            index,
            name,
            declared_type: ty.as_deref(),
            span: *span,
            fallthrough,
            merge_id,
            instructions,
            arms,
            carried,
            tests,
        };
        match returning_else {
            Some(branch) => self.finish_if_owner_return(input, else_id, branch),
            None => self.finish_if_owner(input),
        }
    }

    /// Lowers the `else` of an owner `if` into `arms` and `tests`, or returns
    /// the `else` block when it ends with `return` and so produces no value.
    fn lower_owner_else<'a>(
        &mut self,
        else_id: BackendBlockId,
        else_branch: Option<&'a IfBranch>,
        span: SourceSpan,
        carried: &[CarriedBinding],
        (arms, tests): (&mut Vec<IfArm>, &mut Vec<BackendBlock>),
    ) -> Result<Option<&'a Block>, BackendContractError> {
        match else_branch {
            Some(IfBranch::Block(branch))
                if matches!(branch.statements.last(), Some(Stmt::Return { .. })) =>
            {
                Ok(Some(branch))
            }
            Some(IfBranch::Block(branch)) => {
                arms.push(self.lower_if_arm(else_id, branch, span, carried)?);
                Ok(None)
            }
            Some(IfBranch::ElseIf(nested)) => {
                self.lower_else_if_arms(else_id, nested, carried, (arms, tests))?;
                Ok(None)
            }
            None => Err(unsupported(span, "value-producing if requires an else branch")),
        }
    }

    /// Finishes an owner `if` whose only value arm is `then`; its `else`
    /// branch, `else_branch` at block `else_id`, returns from the verb.
    fn finish_if_owner_return(
        &mut self,
        input: IfOwnerInput<'_>,
        else_id: BackendBlockId,
        else_branch: &Block,
    ) -> Result<BackendBlock, BackendContractError> {
        let IfOwnerInput {
            id,
            block,
            index,
            name,
            declared_type,
            span,
            fallthrough,
            merge_id,
            instructions,
            arms,
            carried,
            ..
        } = input;
        let Some((mut then_block, then_value, then_state)) = arms.into_iter().next() else {
            return Err(unsupported(span, "if owner has no value arm"));
        };
        let else_block = self.return_branch(else_id, else_branch, span)?;
        let result_type = self
            .provider
            .value_type(then_value)
            .ok_or_else(|| unsupported(span, "if branch result type is unavailable"))?;
        let result = self.provider.allocate_value(result_type);
        self.provider.copy_value_metadata(then_value, result);
        let state_parameters = self.merge_state_parameters(&carried, span);
        let mut merge_instructions = Vec::new();
        self.provider.bind_owner(name, result, declared_type, span, &mut merge_instructions)?;
        let continuation =
            Block { statements: block.statements[index + 1..].to_vec(), span: block.span };
        let mut continuation_block =
            self.lower_block_in_scope(merge_id, &continuation, fallthrough)?;
        continuation_block.parameters =
            merge_parameters(result, result_type, state_parameters, span);
        continuation_block.instructions.splice(0..0, merge_instructions);
        let then_arguments = state_arguments(&carried, &then_state, span);
        append_if_owner_jump(
            &mut then_block,
            merge_id,
            (then_value, result_type),
            then_arguments,
            span,
        );
        self.blocks.push(continuation_block);
        self.blocks.push(then_block);
        self.blocks.push(else_block);
        Ok(BackendBlock { parameters: Vec::new(), id, instructions })
    }

    /// Integer branch values of different types: an unsuffixed literal takes
    /// the type of a branch value that is not one (ADR-0119), so every arm
    /// hands the merge block a value of that type.
    fn unify_integer_arms(
        &mut self,
        arms: &mut [IfArm],
        span: SourceSpan,
    ) -> Result<bool, BackendContractError> {
        let typed = arms.iter().find_map(|(arm, value, _)| {
            let defined_by_literal = self.provider.is_literal_typed(*value)
                || arm.instructions.iter().any(|instruction| {
                    matches!(instruction, BackendInstruction::Constant { result, .. } if result == value)
                });
            self.provider.value_type(*value).filter(|ty| {
                !defined_by_literal && matches!(ty, BackendValueType::Integer { .. })
            })
        });
        let Some(target) = typed else {
            let literal = |(arm, value, _): &IfArm| {
                self.provider.is_literal_typed(*value)
                    || arm.instructions.iter().any(|instruction| {
                        matches!(instruction, BackendInstruction::Constant { result, .. } if result == value)
                    })
            };
            return Ok(arms.iter().all(literal));
        };
        for (arm, value, _) in arms.iter_mut() {
            let is_integer =
                matches!(self.provider.value_type(*value), Some(BackendValueType::Integer { .. }));
            if is_integer && self.provider.value_type(*value) != Some(target) {
                *value = self.provider.coerce_value_to_type(
                    *value,
                    Some(target),
                    span,
                    &mut arm.instructions,
                )?;
            }
        }
        Ok(false)
    }

    fn finish_if_owner(
        &mut self,
        input: IfOwnerInput<'_>,
    ) -> Result<BackendBlock, BackendContractError> {
        let IfOwnerInput {
            id,
            block,
            index,
            name,
            declared_type,
            span,
            fallthrough,
            merge_id,
            instructions,
            mut arms,
            carried,
            tests,
        } = input;
        let literal_typed = self.unify_integer_arms(&mut arms, span)?;
        let first_value = arms[0].1;
        let result_type = self
            .provider
            .value_type(first_value)
            .ok_or_else(|| unsupported(span, "if branch result type is unavailable"))?;
        if arms.iter().any(|(_, value, _)| self.provider.value_type(*value) != Some(result_type)) {
            return Err(unsupported(span, "if branches have different value types"));
        }
        let result = self.provider.allocate_value(result_type);
        self.provider.copy_value_metadata(first_value, result);
        if literal_typed && matches!(result_type, BackendValueType::Integer { .. }) {
            self.provider.mark_literal_typed(result);
        }
        let state_parameters = self.merge_state_parameters(&carried, span);
        let mut merge_instructions = Vec::new();
        self.provider.bind_owner(name, result, declared_type, span, &mut merge_instructions)?;
        let continuation =
            Block { statements: block.statements[index + 1..].to_vec(), span: block.span };
        let mut continuation_block =
            self.lower_block_in_scope(merge_id, &continuation, fallthrough)?;
        continuation_block.parameters =
            merge_parameters(result, result_type, state_parameters, span);
        continuation_block.instructions.splice(0..0, merge_instructions);
        self.blocks.push(continuation_block);
        self.blocks.extend(tests);
        for (mut arm, value, state) in arms {
            let arguments = state_arguments(&carried, &state, span);
            append_if_owner_jump(&mut arm, merge_id, (value, result_type), arguments, span);
            self.blocks.push(arm);
        }
        Ok(BackendBlock { parameters: Vec::new(), id, instructions })
    }

    /// Lowers the `else if` chain `nested` starting at block `test_id`: each
    /// condition gets a test block that branches to its arm or to the next
    /// test, so only the selected arm runs.
    fn lower_else_if_arms(
        &mut self,
        test_id: BackendBlockId,
        nested: &Expr,
        carried: &[CarriedBinding],
        (arms, tests): (&mut Vec<IfArm>, &mut Vec<BackendBlock>),
    ) -> Result<(), BackendContractError> {
        let Expr::If { condition, then_branch, else_branch, span } = nested else {
            return Err(unsupported(crate::parser::expression_span(nested), "`else if` expected"));
        };
        let mut instructions = Vec::new();
        let condition = self.provider.lower_expression(condition, &mut instructions)?;
        let then_id = self.allocate_block();
        let next_id = self.allocate_block();
        append_if_owner_branch(&mut instructions, condition, then_id, next_id, *span);
        tests.push(BackendBlock { parameters: Vec::new(), id: test_id, instructions });
        arms.push(self.lower_if_arm(then_id, then_branch, *span, carried)?);
        match else_branch {
            Some(IfBranch::Block(block)) => {
                arms.push(self.lower_if_arm(next_id, block, *span, carried)?);
                Ok(())
            }
            Some(IfBranch::ElseIf(next)) => {
                self.lower_else_if_arms(next_id, next, carried, (arms, tests))
            }
            None => Err(unsupported(*span, "value-producing if requires an else branch")),
        }
    }

    /// Lowers one branch of an `if` value with the state it leaves the
    /// carried scalars in.
    fn lower_if_arm(
        &mut self,
        id: BackendBlockId,
        branch: &Block,
        span: SourceSpan,
        carried: &[CarriedBinding],
    ) -> Result<IfArm, BackendContractError> {
        let ((block, value), state) = self.lower_arm_with_state(carried, |lowering| {
            lowering.lower_if_value_branch(id, branch, span)
        })?;
        Ok((block, value, state))
    }

    fn lower_if_value_branch(
        &mut self,
        id: BackendBlockId,
        branch: &Block,
        span: SourceSpan,
    ) -> Result<(BackendBlock, BackendValueId), BackendContractError> {
        if let Some(Stmt::If { condition, then_branch, else_branch, .. }) = branch.statements.last()
            && let Expr::BoolLiteral { value, .. } = condition
        {
            let selected = if *value {
                then_branch
            } else if let Some(IfBranch::Block(block)) = else_branch {
                block
            } else {
                return Err(unsupported(span, "constant if value branch has no selected block"));
            };
            return self.lower_if_value_branch(id, selected, span);
        }
        let Some(Stmt::Expression { expression, .. }) = branch.statements.last() else {
            return Err(unsupported(span, "if value branch requires a tail expression"));
        };
        self.provider.enter_scope(branch.span);
        // A `?` statement of the arm splits it, so its value is lowered in the
        // block where the arm continues (bug #130).
        let prefix = &branch.statements[..branch.statements.len() - 1];
        let mut tail = self.lower_arm_statements(id, prefix, branch.span, Vec::new())?;
        if tail.diverged {
            return Err(unsupported(span, "if value branch returns before its value"));
        }
        let value = self.provider.lower_expression(expression, &mut tail.instructions)?;
        // The branch hands its value to the merge block here, which ends its scope.
        self.provider.emit_scope_end(branch.span, &mut tail.instructions);
        self.provider.exit_scope(branch.span, &mut tail.instructions)?;
        Ok((tail.into_block(), value))
    }

    /// Lowers `return if ..`: each branch returns on its own from the state
    /// the scalars had before the conditional.
    /// REQ-CG-0010
    pub(super) fn lower_if_return(
        &mut self,
        id: BackendBlockId,
        expression: &Expr,
        span: SourceSpan,
        mut instructions: Vec<BackendInstruction>,
    ) -> Result<BackendBlock, BackendContractError> {
        let Expr::If { condition, then_branch, else_branch, .. } = expression else {
            return Err(unsupported(span, "value-producing if expression expected"));
        };
        let condition = self.provider.lower_expression(condition, &mut instructions)?;
        let then_id = self.allocate_block();
        let else_id = self.allocate_block();
        instructions.push(BackendInstruction::Branch {
            condition,
            then_block: then_id,
            else_block: else_id,
            then_arguments: Vec::new(),
            else_arguments: Vec::new(),
            span,
        });
        // Each branch returns on its own, and starts from the state of the
        // scalars before the conditional.
        let carried = self.if_value_carried(then_branch, else_branch.as_ref());
        let (then_block, _) = self.lower_arm_with_state(&carried, |lowering| {
            lowering.return_branch(then_id, then_branch, span)
        })?;
        self.blocks.push(then_block);
        let (else_block, _) =
            self.lower_arm_with_state(&carried, |lowering| match else_branch {
                Some(IfBranch::Block(block)) => lowering.return_branch(else_id, block, span),
                Some(IfBranch::ElseIf(nested)) => {
                    lowering.lower_if_return(else_id, nested, span, Vec::new())
                }
                None => Err(unsupported(span, "value-producing if requires an else branch")),
            })?;
        self.blocks.push(else_block);
        Ok(BackendBlock { parameters: Vec::new(), id, instructions })
    }

    fn return_branch(
        &mut self,
        id: BackendBlockId,
        branch: &Block,
        span: SourceSpan,
    ) -> Result<BackendBlock, BackendContractError> {
        let mut branch = branch.clone();
        let Some(last) = branch.statements.last_mut() else {
            return Err(unsupported(span, "value-producing if branch is empty"));
        };
        // The branch leaves the verb with a `return` of its own, whose exit
        // list the analyzer planned under the branch's span (ADR-0125): its
        // value is returned, or, in a verb without a result, the branch runs
        // as statements and then returns. A branch the lowering synthesised
        // has no list and leaves through the `return` statement at `span`.
        let exit_span = if self.provider.has_return_exit(branch.span) { branch.span } else { span };
        let exit = Stmt::Return { value: None, span: exit_span };
        match last {
            Stmt::Expression { expression, .. } if !self.returns_unit() => {
                *last = Stmt::Return { value: Some(expression.clone()), span: exit_span };
            }
            Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => {}
            _ if self.returns_unit() => branch.statements.push(exit),
            _ => {}
        }
        self.lower_block(id, &branch, None)
    }
}

/// The parameters of the merge block: the value of the `if`, then the state
/// of each carried scalar.
fn merge_parameters(
    result: BackendValueId,
    result_type: BackendValueType,
    state: Vec<BackendBlockParameter>,
    span: SourceSpan,
) -> Vec<BackendBlockParameter> {
    let mut parameters = vec![BackendBlockParameter { value: result, ty: result_type, span }];
    parameters.extend(state);
    parameters
}

fn append_if_owner_jump(
    block: &mut BackendBlock,
    merge_id: BackendBlockId,
    (value, value_type): (BackendValueId, BackendValueType),
    state: Vec<BackendEdgeArgument>,
    span: SourceSpan,
) {
    let mut arguments = vec![BackendEdgeArgument { value, ty: value_type, span }];
    arguments.extend(state);
    block.instructions.push(BackendInstruction::Jump { target: merge_id, arguments, span });
}

fn append_if_owner_branch(
    instructions: &mut Vec<BackendInstruction>,
    condition: BackendValueId,
    then_block: BackendBlockId,
    else_block: BackendBlockId,
    span: SourceSpan,
) {
    instructions.push(BackendInstruction::Branch {
        condition,
        then_block,
        else_block,
        then_arguments: Vec::new(),
        else_arguments: Vec::new(),
        span,
    });
}
