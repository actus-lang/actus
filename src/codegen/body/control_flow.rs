// Structured control-flow lowering for the body backend.

use super::loops::carried::collect_case_branch_names;
use super::statement_blocks::OpenBlock;
use super::{BackendContractError, BackendInstruction, BodyLowering};
use crate::ast::{Block, Expr, Stmt};
use crate::lexer::SourceSpan;

impl<P: super::BackendExpressionProvider> BodyLowering<'_, P> {
    pub(super) fn lower_case_return_statement(
        &mut self,
        open: &mut OpenBlock,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        if case_requires_continuation(expression) {
            return self.lower_case_expression_statement(open, expression, span);
        }
        let instructions = std::mem::take(open.instructions());
        let block = self.lower_case_return(open.current.id, expression, span, instructions)?;
        *open.instructions() = block.instructions;
        Ok(())
    }

    pub(super) fn lower_if_return_statement(
        &mut self,
        open: &mut OpenBlock,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let instructions = std::mem::take(open.instructions());
        let block = self.lower_if_return(open.current.id, expression, span, instructions)?;
        *open.instructions() = block.instructions;
        Ok(())
    }

    pub(super) fn lower_if_statement(
        &mut self,
        open: &mut OpenBlock,
        statement: &Stmt,
    ) -> Result<(), BackendContractError> {
        let Stmt::If { condition, then_branch, else_branch, span, .. } = statement else {
            unreachable!()
        };
        let continuation = self.allocate_block();
        let lowered = self.lower_if(
            condition,
            then_branch,
            else_branch.as_ref(),
            *span,
            continuation,
            open.instructions(),
        )?;
        if !lowered.terminates {
            self.go_on_in(open, continuation, lowered.parameters, Vec::new());
        }
        Ok(())
    }

    pub(super) fn lower_case_expression_statement(
        &mut self,
        open: &mut OpenBlock,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let continuation = self.allocate_block();
        let id = open.current.id;
        let carried = self.case_carried_bindings(expression);
        let instructions = std::mem::take(open.instructions());
        let (block, parameters) = if carried.is_empty() {
            let mut instructions = instructions;
            let block =
                self.lower_case_statement(id, expression, span, continuation, &mut instructions)?;
            (block, Vec::new())
        } else {
            self.lower_case_statement_with_carried(
                id,
                expression,
                span,
                continuation,
                &carried,
                instructions,
            )?
        };
        *open.instructions() = block.instructions;
        self.go_on_in(open, continuation, parameters, Vec::new());
        Ok(())
    }

    fn case_carried_bindings(&self, expression: &Expr) -> Vec<super::loops::CarriedBinding> {
        let Expr::Case { branches, .. } = expression else { return Vec::new() };
        let mut names = Vec::new();
        let mut lent = Vec::new();
        collect_case_branch_names(branches, &mut names, &mut lent);
        names.extend(self.scalar_names(lent));
        self.carried_bindings(names)
    }

    pub(super) fn lower_nested_block_statement(
        &mut self,
        open: &mut OpenBlock,
        nested: &Block,
    ) -> Result<(), BackendContractError> {
        let nested_id = self.allocate_block();
        let continuation = self.allocate_block();
        open.instructions().push(BackendInstruction::Jump {
            target: nested_id,
            arguments: Vec::new(),
            span: nested.span,
        });
        let nested_block = self.lower_block(nested_id, nested, Some(continuation))?;
        self.blocks.push(nested_block);
        self.go_on_in(open, continuation, Vec::new(), Vec::new());
        Ok(())
    }
}

fn case_requires_continuation(expression: &Expr) -> bool {
    let Expr::Case { branches, .. } = expression else { return false };
    branches.iter().any(|branch| {
        let crate::ast::CaseBody::Block(block) = &branch.body else { return false };
        !block.statements.last().is_some_and(|statement| {
            matches!(
                statement,
                Stmt::Expression { .. }
                    | Stmt::If { .. }
                    | Stmt::Return { .. }
                    | Stmt::Break { .. }
                    | Stmt::Continue { .. }
            )
        })
    })
}
