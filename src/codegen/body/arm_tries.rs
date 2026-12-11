//! A `?` among the statements of a value arm (bug #130): the arm of an `if` or
//! a `case` whose value an owner receives is lowered statement by statement
//! into the block that ends with its value, but a `?` leaves that block. The
//! semantic normalization makes every such `?` a statement of the arm
//! (`erg v = load()?;`), and this lowering splits the arm there, as a `?`
//! statement of any other block does: the `Err` path returns from the verb with
//! the exit list the analyzer planned for the `?` (ADR-0125), and the `Ok`
//! path continues the arm in a new block that receives the payload, so the
//! arm's value reaches the merge from the last block of the arm.
//!
//! REQ-CLEAN-0050, REQ-CLEAN-0051: the arm is split at each `?` statement and the arm that is
//! not taken runs nothing.

use super::lowering::{is_case_condition, is_structured_statement};
use super::try_exits::{exit_return_error, try_operand};
use super::try_value::append_try_condition_branch;
use super::{
    BackendBlock, BackendBlockId, BackendBlockParameter, BackendContractError, BackendEdgeArgument,
    BackendExpressionProvider, BackendInstruction, BodyLowering,
};
use crate::ast::{Block, Expr, Stmt};
use crate::lexer::SourceSpan;

/// The block in which the lowering of a value arm continues: the arm's first
/// block, or the block that the `Ok` path of its last `?` entered, with the
/// payload parameter of that block. `diverged` holds when the arm returned
/// from the verb (`return load()?;`), so it produces no value.
pub(super) struct ArmTail {
    pub(super) id: BackendBlockId,
    pub(super) parameters: Vec<BackendBlockParameter>,
    pub(super) instructions: Vec<BackendInstruction>,
    pub(super) diverged: bool,
}

impl ArmTail {
    /// The arm's current block with its instructions, as it stands.
    pub(super) fn into_block(self) -> BackendBlock {
        BackendBlock { parameters: self.parameters, id: self.id, instructions: self.instructions }
    }
}

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    /// Lowers `statements` of a value arm, starting in block `id` with
    /// `instructions`, and returns the block in which the arm continues. Each
    /// `?` statement (`erg v = e?;`, `x = e?;`, `e?;`, `return e?;`) ends the
    /// current block with the test of its `Result`; every other statement is
    /// lowered in place.
    pub(super) fn lower_arm_statements(
        &mut self,
        id: BackendBlockId,
        statements: &[Stmt],
        span: SourceSpan,
        instructions: Vec<BackendInstruction>,
    ) -> Result<ArmTail, BackendContractError> {
        if statements
            .iter()
            .any(|statement| is_structured_statement(statement) || is_case_condition(statement))
        {
            return self.lower_arm_block(id, statements, span, instructions);
        }
        let mut tail = ArmTail { id, parameters: Vec::new(), instructions, diverged: false };
        for (index, statement) in statements.iter().enumerate() {
            match statement {
                Stmt::OwnerDecl {
                    name, ty, initializer: Expr::Try { expression, span }, ..
                } => {
                    self.split_arm_try(&mut tail, expression, *span, Some((name, ty.as_deref())))?;
                }
                Stmt::Expression { expression: Expr::Try { expression, span }, .. } => {
                    self.split_arm_try(&mut tail, expression, *span, None)?;
                }
                Stmt::Assignment { value: Expr::Try { .. }, .. } => {
                    self.split_arm_try_assignment(&mut tail, statement)?;
                }
                Stmt::Return { value: Some(Expr::Try { expression, span }), span: exit } => {
                    let instructions = std::mem::take(&mut tail.instructions);
                    let block = self.lower_try_return_statement(
                        tail.id,
                        *exit,
                        expression,
                        *span,
                        instructions,
                    )?;
                    tail.instructions = block.instructions;
                    tail.diverged = true;
                    return Ok(tail);
                }
                _ => self.lower_statement(statement, &mut tail.instructions)?,
            }
            self.own_reassigned_owner(statements, index, &mut tail.instructions);
        }
        Ok(tail)
    }

    /// A `?` assignment of an arm: the payload is bound to a synthetic owner
    /// first, as for a `?` assignment of any other block.
    fn split_arm_try_assignment(
        &mut self,
        tail: &mut ArmTail,
        statement: &Stmt,
    ) -> Result<(), BackendContractError> {
        let Stmt::Assignment { target, value: Expr::Try { expression, span }, span: at } =
            statement
        else {
            return Ok(());
        };
        let name = format!("__try_assignment_{}_{}", span.start, span.end);
        self.split_arm_try(tail, expression, *span, Some((&name, None)))?;
        let read = Expr::Identifier { name, span: *at };
        let assignment = Stmt::Assignment { target: target.clone(), value: read, span: *at };
        self.lower_statement(&assignment, &mut tail.instructions)
    }

    /// Lowers the statements of a value arm as a block of their own, for an
    /// arm that holds a conditional value or any other statement that has
    /// branches of its own (REQ-CG-0009): the statements run in the blocks
    /// that the general lowering makes, and fall through to a new block, where
    /// the arm continues with its value. `span` is the span of the arm;
    /// `instructions` are those that precede the statements in block `id`.
    /// When no path reaches the end of the statements, the arm leaves the verb
    /// and `diverged` holds.
    fn lower_arm_block(
        &mut self,
        id: BackendBlockId,
        statements: &[Stmt],
        span: SourceSpan,
        instructions: Vec<BackendInstruction>,
    ) -> Result<ArmTail, BackendContractError> {
        let value_id = self.allocate_block();
        let block = Block { statements: statements.to_vec(), span };
        let mut entry = self.lower_block_in_scope(id, &block, Some(value_id))?;
        entry.instructions.splice(0..0, instructions);
        let reached = std::iter::once(&entry)
            .chain(self.blocks.iter())
            .any(|candidate| leads_to(&candidate.instructions, value_id));
        if !reached {
            let BackendBlock { parameters, instructions, .. } = entry;
            return Ok(ArmTail { id, parameters, instructions, diverged: true });
        }
        self.blocks.push(entry);
        Ok(ArmTail {
            id: value_id,
            parameters: Vec::new(),
            instructions: Vec::new(),
            diverged: false,
        })
    }

    /// Ends the current block of `tail` with the test of the `Result` that
    /// `expression` produces: the `Err` path returns it from the verb after the
    /// cleanup planned for the `?` at `span`, and the `Ok` path enters a new
    /// block that receives the payload and binds it to `owner` when there is
    /// one, or releases it there when there is none; `tail` then continues in
    /// that block.
    /// REQ-CLEAN-0050, BUG-0218: the payload the new block receives keeps the nominal type of the
    /// payload, so the owner it is bound to is released by that type.
    /// REQ-CLEAN-0083, BUG-0221: the payload of a `?` statement of the arm is released.
    fn split_arm_try(
        &mut self,
        tail: &mut ArmTail,
        expression: &Expr,
        span: SourceSpan,
        owner: Option<(&str, Option<&str>)>,
    ) -> Result<(), BackendContractError> {
        let source = try_operand(self.provider, expression, &mut tail.instructions)?;
        let condition = self.provider.lower_enum_variant_condition_value(
            source,
            "Ok",
            span,
            &mut tail.instructions,
        )?;
        let ok_block = self.allocate_block();
        let error_block = self.allocate_block();
        let next = self.allocate_block();
        let mut ok_instructions;
        let mut parameters = Vec::new();
        let mut arguments = Vec::new();
        let mut instructions = Vec::new();
        if let Some((name, declared_type)) = owner {
            let (payload_instructions, payload, payload_type) =
                self.lower_try_payload(source, span)?;
            ok_instructions = payload_instructions;
            // The binding that receives the arm's value takes this metadata at the merge.
            let received = self.provider.allocate_value(payload_type);
            self.provider.copy_value_metadata(payload, received);
            parameters.push(BackendBlockParameter { value: received, ty: payload_type, span });
            arguments.push(BackendEdgeArgument { value: payload, ty: payload_type, span });
            self.provider.bind_owner(name, received, declared_type, span, &mut instructions)?;
        } else {
            ok_instructions = self.release_discarded_try_payload(source, span)?;
        }
        ok_instructions.push(BackendInstruction::Jump { target: next, arguments, span });
        self.blocks.push(BackendBlock {
            parameters: Vec::new(),
            id: ok_block,
            instructions: ok_instructions,
        });
        let error_instructions = exit_return_error(self.provider, source, span, span)?;
        self.blocks.push(BackendBlock {
            parameters: Vec::new(),
            id: error_block,
            instructions: error_instructions,
        });
        append_try_condition_branch(&mut tail.instructions, condition, ok_block, error_block, span);
        let finished = std::mem::replace(
            tail,
            ArmTail { id: next, parameters, instructions, diverged: false },
        );
        self.blocks.push(finished.into_block());
        Ok(())
    }
}

/// Whether the terminator of a block jumps or branches to `target`.
fn leads_to(instructions: &[BackendInstruction], target: BackendBlockId) -> bool {
    match instructions.last() {
        Some(BackendInstruction::Jump { target: jump, .. }) => *jump == target,
        Some(BackendInstruction::Branch { then_block, else_block, .. }) => {
            *then_block == target || *else_block == target
        }
        _ => false,
    }
}
