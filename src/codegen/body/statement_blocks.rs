//! The statements of a block, lowered one after the other.
//!
//! A statement with branches or a loop ends the backend block it stands in,
//! and the statements after it go on in a new one. [`OpenBlock`] is the block
//! that the next statement goes into, so a verb with many such statements is
//! lowered in one pass over them, without nesting.

use std::collections::BTreeMap;

use super::case::nested::normalize_block;
use super::contract::{statement_span, terminates};
use super::loops::carried::collect_statement_assignment_names;
use super::{
    BackendBlock, BackendBlockId, BackendBlockParameter, BackendContractError,
    BackendExpressionProvider, BackendInstruction, BodyLowering,
};
use crate::ast::{BindingOrigin, Block, Expr, Stmt};
use crate::lexer::SourceSpan;

/// The backend block that takes the next statement, and the one where the
/// statements started once they went on in another.
pub(super) struct OpenBlock {
    entry: Option<BackendBlock>,
    pub(super) current: BackendBlock,
}

impl OpenBlock {
    pub(super) fn new(id: BackendBlockId, instructions: Vec<BackendInstruction>) -> Self {
        let current = BackendBlock { id, parameters: Vec::new(), instructions };
        Self { entry: None, current }
    }

    pub(super) fn instructions(&mut self) -> &mut Vec<BackendInstruction> {
        &mut self.current.instructions
    }

    /// Whether control has left the statements: nothing runs after the last
    /// instruction.
    pub(super) fn is_left(&self) -> bool {
        terminates(self.current.instructions.last())
    }
}

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    pub(in crate::codegen) fn lower_block(
        &mut self,
        id: BackendBlockId,
        block: &Block,
        fallthrough: Option<BackendBlockId>,
    ) -> Result<BackendBlock, BackendContractError> {
        self.provider.enter_scope(block.span);
        self.open_scopes.push((block.span, fallthrough));
        let result = self.lower_block_in_scope(id, block, fallthrough);
        self.open_scopes.pop();
        self.provider.exit_scope_without_cleanup()?;
        result
    }

    /// Lowers the statements of `block`, starting in the backend block `id`,
    /// which is returned; the blocks they go on in are added to the body.
    pub(super) fn lower_block_in_scope(
        &mut self,
        id: BackendBlockId,
        block: &Block,
        fallthrough: Option<BackendBlockId>,
    ) -> Result<BackendBlock, BackendContractError> {
        let block = normalize_block(&*self.provider, block, &mut self.node_ids);
        debug_assert!(
            block.node_identity_faults("the verb being lowered", &self.node_ids).is_empty(),
            "REQ-CG-0048 does not hold after the hoisting of a block: {:?}",
            block.node_identity_faults("the verb being lowered", &self.node_ids)
        );
        self.record_entry_bindings(id);
        let mut open = OpenBlock::new(id, Vec::new());
        self.lower_statements(&mut open, &block.statements)?;
        self.end_statements(&mut open, block.span, fallthrough);
        let OpenBlock { entry, current } = open;
        Ok(match entry {
            Some(entry) => {
                self.blocks.push(current);
                entry
            }
            None => current,
        })
    }

    /// Lowers the statements of a value arm, starting in the backend block
    /// `id` after `instructions`, and returns the block in which the arm goes
    /// on with its value. When the statements leave the verb or the loop, the
    /// block ends with a terminator.
    /// REQ-CLEAN-0050, REQ-CLEAN-0051
    pub(super) fn lower_arm_statements(
        &mut self,
        id: BackendBlockId,
        statements: &[Stmt],
        instructions: Vec<BackendInstruction>,
    ) -> Result<OpenBlock, BackendContractError> {
        let mut open = OpenBlock::new(id, instructions);
        self.lower_statements(&mut open, statements)?;
        self.blocks.extend(open.entry.take());
        Ok(open)
    }

    /// The statements go on in the new backend block `id`, which takes
    /// `parameters` and starts with `instructions`.
    pub(super) fn go_on_in(
        &mut self,
        open: &mut OpenBlock,
        id: BackendBlockId,
        parameters: Vec<BackendBlockParameter>,
        instructions: Vec<BackendInstruction>,
    ) {
        self.record_entry_bindings(id);
        let next = BackendBlock { id, parameters, instructions };
        let ended = std::mem::replace(&mut open.current, next);
        match open.entry {
            Some(_) => self.blocks.push(ended),
            None => open.entry = Some(ended),
        }
    }

    /// REQ-CLEAN-0076: records the value of each binding when the block is entered, for its cleanup.
    fn record_entry_bindings(&mut self, id: BackendBlockId) {
        self.block_bindings.insert(id, self.provider.snapshot_bindings());
    }

    /// Lowers `statements`, however many, one after the other.
    /// REQ-CG-0041
    fn lower_statements(
        &mut self,
        open: &mut OpenBlock,
        statements: &[Stmt],
    ) -> Result<(), BackendContractError> {
        let reassigned = last_assignments(statements);
        for (index, statement) in statements.iter().enumerate() {
            if let Stmt::OwnerDecl { origin: BindingOrigin::Lowering, name, .. } = statement {
                self.provider.declare_step(name);
            }
            if !self.lower_structured_statement(open, statement)? {
                self.lower_statement(statement, open.instructions())?;
            }
            if statement.always_leaves() && !open.is_left() {
                // The block that the arms of the statement would go on in, which none reaches.
                let reason = "a path that leaves goes on".to_owned();
                let trap = BackendInstruction::Trap { reason, span: statement_span(statement) };
                open.instructions().push(trap);
            }
            if open.is_left() {
                break;
            }
            if let Stmt::OwnerDecl { name, .. } = statement
                && reassigned.get(name).is_some_and(|last| *last > index)
            {
                self.own_reassigned_owner(statement, open.instructions());
            }
        }
        Ok(())
    }

    /// Lowers a statement that has blocks of its own; returns whether
    /// `statement` is one.
    fn lower_structured_statement(
        &mut self,
        open: &mut OpenBlock,
        statement: &Stmt,
    ) -> Result<bool, BackendContractError> {
        match statement {
            Stmt::Loop(body) => self.lower_loop_statement(open, body)?,
            Stmt::ForRange { .. } => self.lower_for_range_statement(open, statement)?,
            Stmt::ForArray { .. } => self.lower_for_array_statement(open, statement)?,
            Stmt::Block(nested) => self.lower_nested_block_statement(open, nested)?,
            Stmt::If { .. } => self.lower_if_statement(open, statement)?,
            Stmt::OwnerDecl { name, ty, initializer, span, .. } => match initializer {
                Expr::If { .. } => self.lower_if_owner_statement(open, statement)?,
                Expr::Case { .. } => {
                    self.lower_case_owner(open, (name, ty.as_deref()), initializer, *span)?
                }
                Expr::Try { expression, span, .. } => {
                    self.lower_try(open, expression, *span, Some((name, ty.as_deref())))?
                }
                _ => return Ok(false),
            },
            Stmt::Return { value: Some(value), span, .. } => match value {
                Expr::If { .. } => self.lower_if_return_statement(open, value, *span)?,
                Expr::Case { .. } => self.lower_case_return_statement(open, value, *span)?,
                Expr::Try { expression, span: at, .. } => {
                    self.lower_try_return(open, *span, expression, *at)?
                }
                _ => return Ok(false),
            },
            Stmt::Expression { expression, span, .. } => match expression {
                Expr::Case { .. } => {
                    self.lower_case_expression_statement(open, expression, *span)?
                }
                Expr::Try { expression, span, .. } => {
                    self.lower_try(open, expression, *span, None)?
                }
                _ => return Ok(false),
            },
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Ends the block that the last statement went into.
    fn end_statements(
        &mut self,
        open: &mut OpenBlock,
        span: SourceSpan,
        fallthrough: Option<BackendBlockId>,
    ) {
        if open.is_left() {
            return;
        }
        let id = open.current.id;
        if let Some(target) = fallthrough {
            self.emit_fallthrough_cleanup(Some(target), open.instructions());
            self.block_exit_bindings.insert(id, self.provider.snapshot_bindings());
            let jump = BackendInstruction::Jump { target, arguments: Vec::new(), span };
            open.instructions().push(jump);
        } else if self.returns_unit() {
            self.emit_fallthrough_cleanup(None, open.instructions());
            self.provider.append_parameter_writebacks(open.instructions());
            open.instructions().push(BackendInstruction::Return { value: None, span });
        }
    }

    /// Ends every open scope that a fallthrough to `target` leaves, innermost
    /// first: the scopes lowered with that fallthrough. A scope that the
    /// lowering opened twice under one span ends once.
    fn emit_fallthrough_cleanup(
        &mut self,
        target: Option<BackendBlockId>,
        instructions: &mut Vec<BackendInstruction>,
    ) {
        let mut ended = Vec::new();
        for (span, scope_target) in self.open_scopes.iter().rev() {
            if *scope_target != target {
                break;
            }
            if !ended.contains(span) {
                ended.push(*span);
            }
        }
        for span in ended {
            self.provider.emit_scope_end(span, instructions);
        }
    }
}

/// The index of the last of `statements` that assigns each name.
fn last_assignments(statements: &[Stmt]) -> BTreeMap<String, usize> {
    let mut last = BTreeMap::new();
    let mut names = Vec::new();
    for (index, statement) in statements.iter().enumerate() {
        collect_statement_assignment_names(statement, &mut names);
        last.extend(names.drain(..).map(|name| (name, index)));
    }
    last
}
