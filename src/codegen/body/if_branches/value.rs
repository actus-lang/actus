use super::arm_state::{ArmState, state_arguments};
use crate::ast::{Block, Expr, IfBranch, Stmt};
use crate::codegen::BackendValueType;
use crate::codegen::body::contract::unsupported;
use crate::codegen::body::loops::CarriedBinding;
use crate::codegen::body::statement_blocks::OpenBlock;
use crate::codegen::body::{
    BackendBlock, BackendBlockId, BackendBlockParameter, BackendContractError, BackendEdgeArgument,
    BackendInstruction, BackendValueId, BodyLowering,
};
use crate::lexer::SourceSpan;

type IfArm = (BackendBlock, BackendValueId, ArmState);

struct IfOwnerInput<'a> {
    name: &'a str,
    declared_type: Option<&'a str>,
    span: SourceSpan,
    merge_id: BackendBlockId,
    /// Each branch block with the value it produces and the state it leaves
    /// the carried scalars in, in source order.
    arms: Vec<IfArm>,
    /// The scalars declared outside that a branch writes (REQ-CG-0010).
    carried: Vec<CarriedBinding>,
}

impl<P: crate::codegen::body::BackendExpressionProvider> BodyLowering<'_, P> {
    /// Lowers `erg name = if ..` with real branches, and merges the state
    /// that the taken branch leaves the scalars it writes in. An arm that
    /// leaves with `return`, `break` or `continue` hands no value to the merge.
    /// REQ-CG-0009, REQ-CG-0010, REQ-CG-0011, BUG-0226
    pub(in crate::codegen::body) fn lower_if_owner_statement(
        &mut self,
        open: &mut OpenBlock,
        statement: &Stmt,
    ) -> Result<(), BackendContractError> {
        let Stmt::OwnerDecl { name, ty, initializer: expression, span, .. } = statement else {
            unreachable!()
        };
        let Expr::If { condition, then_branch, else_branch, .. } = expression else {
            return Err(unsupported(*span, "value-producing if expression expected"));
        };
        let condition = self.provider.lower_expression(condition, open.instructions())?;
        let merge_id = self.allocate_block();
        let then_id = self.allocate_block();
        let else_id = self.allocate_block();
        append_if_owner_branch(open.instructions(), condition, then_id, else_id, *span);
        let carried = self.if_value_carried(then_branch, else_branch.as_ref());
        let (mut arms, mut valueless) = (Vec::new(), Vec::new());
        let lowered = (&mut arms, &mut valueless);
        self.lower_owner_arm(then_id, then_branch, *span, &carried, lowered)?;
        let lowered = (&mut arms, &mut valueless);
        self.lower_owner_else(else_id, else_branch.as_ref(), *span, &carried, lowered)?;
        self.blocks.extend(valueless);
        if arms.is_empty() {
            // Every arm leaves the verb or the loop: nothing runs after the conditional.
            return Ok(());
        }
        let declared_type = ty.as_deref();
        let input = IfOwnerInput { name, declared_type, span: *span, merge_id, arms, carried };
        self.finish_if_owner(open, input)
    }

    /// Lowers the `else` of an owner `if` into `arms` and `valueless`.
    fn lower_owner_else(
        &mut self,
        else_id: BackendBlockId,
        else_branch: Option<&IfBranch>,
        span: SourceSpan,
        carried: &[CarriedBinding],
        lowered: (&mut Vec<IfArm>, &mut Vec<BackendBlock>),
    ) -> Result<(), BackendContractError> {
        match else_branch {
            Some(IfBranch::Block(branch)) => {
                self.lower_owner_arm(else_id, branch, span, carried, lowered)
            }
            Some(IfBranch::ElseIf(nested)) => {
                self.lower_else_if_arms(else_id, nested, carried, lowered)
            }
            None => Err(unsupported(span, "value-producing if requires an else branch")),
        }
    }

    /// Lowers one arm of an `if` value: into `arms` with the value it hands to
    /// the merge, or, when it leaves with `return`, `break` or `continue`, into
    /// `valueless`, from the state the scalars had before the conditional. The
    /// arm that leaves takes no part in the value; its exit runs only when it
    /// is taken.
    /// REQ-CG-0009, REQ-CG-0011, BUG-0226
    fn lower_owner_arm(
        &mut self,
        id: BackendBlockId,
        branch: &Block,
        span: SourceSpan,
        carried: &[CarriedBinding],
        (arms, valueless): (&mut Vec<IfArm>, &mut Vec<BackendBlock>),
    ) -> Result<(), BackendContractError> {
        if branch.always_leaves() {
            let (block, _) = self.lower_arm_with_state(carried, |lowering| {
                lowering.return_branch(id, branch, span)
            })?;
            valueless.push(block);
        } else {
            let ((block, value), state) = self.lower_arm_with_state(carried, |lowering| {
                lowering.lower_if_value_branch(id, branch, span)
            })?;
            match value {
                Some(value) => arms.push((block, value, state)),
                None => valueless.push(block),
            }
        }
        Ok(())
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
        open: &mut OpenBlock,
        input: IfOwnerInput<'_>,
    ) -> Result<(), BackendContractError> {
        let IfOwnerInput { name, declared_type, span, merge_id, mut arms, carried } = input;
        let literal_typed = self.unify_integer_arms(&mut arms, span)?;
        let first_value = arms[0].1;
        let result_type = self
            .provider
            .value_type(first_value)
            .ok_or_else(|| unsupported(span, "if branch result type is unavailable"))?;
        if arms.iter().any(|(_, value, _)| self.provider.value_type(*value) != Some(result_type)) {
            return Err(unsupported(span, "if branches have different value types"));
        }
        let result = self.merge_value(&mut arms, result_type, span);
        if literal_typed && matches!(result_type, BackendValueType::Integer { .. }) {
            self.provider.mark_literal_typed(result);
        }
        let state_parameters = self.merge_state_parameters(&carried, span);
        let mut merge_instructions = Vec::new();
        self.provider.bind_owner(name, result, declared_type, span, &mut merge_instructions)?;
        let parameters = merge_parameters(result, result_type, state_parameters, span);
        self.go_on_in(open, merge_id, parameters, merge_instructions);
        for (mut arm, value, state) in arms {
            let arguments = state_arguments(&carried, &state, span);
            append_if_owner_jump(&mut arm, merge_id, (value, result_type), arguments, span);
            self.blocks.push(arm);
        }
        Ok(())
    }

    /// Lowers the `else if` chain `nested` starting at block `test_id`: each
    /// condition gets a test block that branches to its arm or to the next
    /// test, so only the selected arm runs.
    fn lower_else_if_arms(
        &mut self,
        test_id: BackendBlockId,
        nested: &Expr,
        carried: &[CarriedBinding],
        (arms, valueless): (&mut Vec<IfArm>, &mut Vec<BackendBlock>),
    ) -> Result<(), BackendContractError> {
        let Expr::If { condition, then_branch, else_branch, span, .. } = nested else {
            return Err(unsupported(crate::parser::expression_span(nested), "`else if` expected"));
        };
        let mut instructions = Vec::new();
        let condition = self.provider.lower_expression(condition, &mut instructions)?;
        let then_id = self.allocate_block();
        let next_id = self.allocate_block();
        append_if_owner_branch(&mut instructions, condition, then_id, next_id, *span);
        valueless.push(BackendBlock { parameters: Vec::new(), id: test_id, instructions });
        self.lower_owner_arm(then_id, then_branch, *span, carried, (arms, valueless))?;
        self.lower_owner_else(next_id, else_branch.as_ref(), *span, carried, (arms, valueless))
    }

    /// Lowers one branch of an `if` value: the block where it ends and the
    /// value it hands over, or none when a statement of the branch leaves the
    /// verb or the loop on every path.
    fn lower_if_value_branch(
        &mut self,
        id: BackendBlockId,
        branch: &Block,
        span: SourceSpan,
    ) -> Result<(BackendBlock, Option<BackendValueId>), BackendContractError> {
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
        let mut tail = self.lower_arm_statements(id, prefix, Vec::new())?;
        if tail.is_left() {
            self.provider.exit_scope_without_cleanup()?;
            return Ok((tail.current, None));
        }
        let value = self.provider.lower_expression(expression, tail.instructions())?;
        let value = self.provider.take_moved_value(expression, value, span, tail.instructions())?;
        // The branch hands its value to the merge block here, which ends its scope.
        self.provider.emit_scope_end(branch.span, tail.instructions());
        self.provider.exit_scope(branch.span, tail.instructions())?;
        Ok((tail.current, Some(value)))
    }

    /// Lowers `return if ..`: each branch returns on its own from the state
    /// the scalars had before the conditional.
    /// REQ-CG-0010
    pub(in crate::codegen::body) fn lower_if_return(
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
                    let block = lowering.else_if_block(nested);
                    lowering.return_branch(else_id, &block, span)
                }
                None => Err(unsupported(span, "value-producing if requires an else branch")),
            })?;
        self.blocks.push(else_block);
        Ok(BackendBlock { parameters: Vec::new(), id, instructions })
    }

    /// The `else` block that the `else if` `nested` of a returned `if` is: its value is `nested`,
    /// which is returned by a statement of its own. The condition is a condition like the first
    /// one: what it needs is bound in the block, so it runs only when the earlier ones fail, and
    /// the right operand of an `&&` or an `||` only when the left one does not decide.
    /// REQ-CG-0009, REQ-CG-0011, REQ-CG-0040
    /// REQ-CG-0048: the `if` keeps its identity; the statement and the block are new nodes.
    fn else_if_block(&mut self, nested: &Expr) -> Block {
        let span = nested.span();
        let value =
            Stmt::Expression { expression: nested.clone(), span, id: self.node_ids.fresh() };
        Block { statements: vec![value], span, id: self.node_ids.fresh() }
    }

    /// Lowers a branch of a returned `if`, or a branch of an `if` value that leaves, as a block
    /// that leaves. The branch leaves the verb with a `return` of its own, whose exit list the
    /// analyzer planned under the branch's span (ADR-0125): its tail value is returned. A branch
    /// the lowering synthesised has no list and leaves through the `return` statement at `span`.
    /// In a verb that returns nothing a branch that comes here leaves a loop and is lowered as it
    /// is written.
    ///
    /// REQ-CG-0048: a tail that is returned is the same statement. REQ-OWN-0108: the `return`
    /// that is made names the tail of the branch as its value. REQ-OWN-0111: an `if` statement
    /// that ends the branch hands its value over, so it is the value that is returned.
    fn return_branch(
        &mut self,
        id: BackendBlockId,
        branch: &Block,
        span: SourceSpan,
    ) -> Result<BackendBlock, BackendContractError> {
        let leaves = self.returns_unit() && branch.always_leaves();
        let mut branch = branch.clone();
        let Some(last) = branch.statements.last_mut() else {
            return Err(unsupported(span, "value-producing if branch is empty"));
        };
        let exit_span = if self.provider.has_return_exit(branch.span) { branch.span } else { span };
        let returned = match &*last {
            _ if leaves => None,
            Stmt::Expression { expression, id, .. } => Some((expression.clone(), *id)),
            // An `if` statement that hands the value of the branch over.
            other => other.if_value().map(|value| (value, self.node_ids.fresh())),
        };
        if let Some((value, id)) = returned {
            *last = Stmt::Return { value, span: exit_span, id };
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

impl<P: crate::codegen::body::BackendExpressionProvider> BodyLowering<'_, P> {
    /// The value at which the arms `arms` of an `if` value meet, with the
    /// type metadata of the first arm. It owns the heap block of a large
    /// aggregate when every arm hands it a block of its own, which every arm
    /// does once one of them does (REQ-CG-0026, REQ-CG-0028).
    fn merge_value(
        &mut self,
        arms: &mut [IfArm],
        result_type: BackendValueType,
        span: SourceSpan,
    ) -> BackendValueId {
        hand_over_arm_blocks(
            self.provider,
            arms.iter_mut().map(|(arm, value, _)| (&mut arm.instructions, value)).collect(),
            span,
        );
        let arm_values = arms.iter().map(|(_, value, _)| *value).collect::<Vec<_>>();
        let result = self.provider.allocate_value(result_type);
        if let Some(first) = arm_values.first() {
            self.provider.copy_value_metadata(*first, result);
        }
        let observes = self.provider.observes(span);
        if !observes && arm_values.iter().all(|value| self.provider.owns_heap_block(*value)) {
            self.provider.remember_owned_heap_block(result);
        }
        result
    }
}

/// Gives every arm of an `if` or a `case` value a heap block of its own when
/// one arm hands over a block: an arm whose large aggregate has none (a call
/// result in the return slot, a parameter) copies it into a new block at the
/// end of its arm, so the merge owns a block on every path and the block an
/// arm handed over is never left behind. Arms none of which owns a block are
/// left as they are: an owner that takes the merge copies it once. The arms of
/// a view hand over nothing: each is the place that it observes.
/// REQ-CG-0028, REQ-CG-0026, REQ-CG-0043
pub(in crate::codegen::body) fn hand_over_arm_blocks<
    P: crate::codegen::body::BackendExpressionProvider + ?Sized,
>(
    provider: &mut P,
    arms: Vec<(&mut Vec<BackendInstruction>, &mut BackendValueId)>,
    span: SourceSpan,
) {
    let owns = |(_, value): &(_, &mut BackendValueId)| provider.owns_heap_block(**value);
    if provider.observes(span) || !arms.iter().any(owns) {
        return;
    }
    for (instructions, value) in arms {
        *value = provider.own_heap_block(*value, span, instructions);
    }
}
