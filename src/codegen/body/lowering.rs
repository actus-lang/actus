use super::super::{
    BackendBlock, BackendBlockId, BackendContractError, BackendEdgeArgument, BackendFailure,
    BackendInstruction, BackendIntegerBinaryOp, BackendValueId, SymbolIdentity,
};
use super::contract::{statement_span, terminates, unsupported, unsupported_name};
use super::provider::{BackendBodyProvider, BackendExpressionProvider};
use super::statements::lower_expression_statement;
use crate::ast::{Block, CompoundAssignmentOp, Expr, Place, Stmt, VerbDecl};
use crate::lexer::SourceSpan;
use crate::semantic::LoopExitKind;
use std::collections::BTreeMap;

pub fn lower_verb_body(
    verb: &VerbDecl,
    provider: &impl BackendBodyProvider,
) -> Result<Vec<BackendBlock>, BackendContractError> {
    let mut legacy = LegacyExpressionProvider { provider };
    lower_verb_body_with_expressions(verb, &mut legacy)
}
pub fn lower_verb_body_with_expressions(
    verb: &VerbDecl,
    provider: &mut impl BackendExpressionProvider,
) -> Result<Vec<BackendBlock>, BackendContractError> {
    let mut lowering = BodyLowering {
        provider,
        next_block: 1,
        blocks: Vec::new(),
        block_bindings: BTreeMap::new(),
        block_exit_bindings: BTreeMap::new(),
        loop_targets: Vec::new(),
        carried_scopes: Vec::new(),
        open_scopes: Vec::new(),
        implicit_unit_return: verb
            .return_type
            .as_ref()
            .is_none_or(|return_type| return_type.ty.name == "Void"),
    };
    let entry = BackendBlockId(0);
    let entry_block = lowering.lower_block(entry, &verb.body, None)?;
    lowering.blocks.insert(0, entry_block);
    Ok(order_blocks(lowering.blocks, entry))
}

fn order_blocks(blocks: Vec<BackendBlock>, entry: BackendBlockId) -> Vec<BackendBlock> {
    fn visit(
        id: BackendBlockId,
        blocks: &[BackendBlock],
        visited: &mut std::collections::BTreeSet<BackendBlockId>,
        order: &mut Vec<BackendBlockId>,
    ) {
        if !visited.insert(id) {
            return;
        }
        order.push(id);
        let Some(block) = blocks.iter().find(|block| block.id == id) else { return };
        let successors = match block.instructions.last() {
            Some(BackendInstruction::Branch { then_block, else_block, .. }) => {
                vec![*then_block, *else_block]
            }
            Some(BackendInstruction::Jump { target, .. }) => vec![*target],
            _ => Vec::new(),
        };
        for successor in successors {
            visit(successor, blocks, visited, order);
        }
    }

    let mut visited = std::collections::BTreeSet::new();
    let mut ids = Vec::with_capacity(blocks.len());
    visit(entry, &blocks, &mut visited, &mut ids);
    for block in &blocks {
        visit(block.id, &blocks, &mut visited, &mut ids);
    }
    ids.into_iter().filter_map(|id| blocks.iter().find(|block| block.id == id).cloned()).collect()
}

pub(in crate::codegen) struct BodyLowering<'a, P> {
    pub(in crate::codegen) provider: &'a mut P,
    pub(super) next_block: u32,
    pub(in crate::codegen) blocks: Vec<BackendBlock>,
    pub(in crate::codegen) block_bindings:
        BTreeMap<BackendBlockId, BTreeMap<String, BackendValueId>>,
    /// The binding values where a block falls through to its successor: the
    /// arguments its edge must carry for each name (if joins).
    pub(super) block_exit_bindings: BTreeMap<BackendBlockId, BTreeMap<String, BackendValueId>>,
    pub(super) loop_targets: Vec<LoopTargets>,
    pub(super) carried_scopes: Vec<Vec<String>>,
    /// The open lexical scopes, innermost last, each with the block its
    /// fallthrough path jumps to (`None` for the verb body, which returns).
    /// Falling through to that block leaves the scope, so that is where its
    /// cleanup runs (ADR-0125).
    pub(super) open_scopes: Vec<(SourceSpan, Option<BackendBlockId>)>,
    implicit_unit_return: bool,
}

#[derive(Clone)]
pub(super) struct LoopTargets {
    pub(super) continue_target: BackendBlockId,
    pub(super) break_target: BackendBlockId,
    pub(super) continue_values: Vec<String>,
    pub(super) break_values: Vec<String>,
}

struct LegacyExpressionProvider<'a, P> {
    provider: &'a P,
}

impl<P: BackendBodyProvider> BackendExpressionProvider for LegacyExpressionProvider<'_, P> {
    fn lower_expression(
        &mut self,
        expression: &Expr,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        self.provider.value_for(expression)
    }

    fn failure_for(
        &mut self,
        expression: &Expr,
    ) -> Result<Option<BackendFailure>, BackendContractError> {
        self.provider.failure_for(expression)
    }

    fn callee_for(
        &mut self,
        callee: &str,
        span: SourceSpan,
    ) -> Result<SymbolIdentity, BackendContractError> {
        self.provider.callee_for(callee, span)
    }
}

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    pub(in crate::codegen) fn returns_unit(&self) -> bool {
        self.implicit_unit_return
    }

    pub(super) fn snapshot_loop_bindings(&self) -> Vec<(String, BackendValueId)> {
        self.loop_targets
            .last()
            .into_iter()
            .flat_map(|targets| targets.continue_values.iter())
            .filter_map(|name| self.provider.binding_value(name).map(|value| (name.clone(), value)))
            .collect()
    }

    pub(super) fn restore_loop_bindings(&mut self, bindings: Vec<(String, BackendValueId)>) {
        for (name, value) in bindings {
            self.provider.set_binding_value(&name, value);
        }
    }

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

    /// REQ-CLEAN-0076: records the value of each binding when the block is entered, for its cleanup.
    pub(super) fn lower_block_in_scope(
        &mut self,
        id: BackendBlockId,
        block: &Block,
        fallthrough: Option<BackendBlockId>,
    ) -> Result<BackendBlock, BackendContractError> {
        self.block_bindings.insert(id, self.provider.snapshot_bindings());
        let normalized = super::case::nested::normalize_block(&*self.provider, block);
        let block = &normalized;
        let mut instructions = Vec::new();
        for (index, statement) in block.statements.iter().enumerate() {
            if is_case_condition(statement) {
                return self.lower_case_condition_statement(
                    id,
                    block,
                    index,
                    statement,
                    fallthrough,
                );
            }
            if is_try_statement(statement) {
                return self.lower_try_statement(
                    id,
                    block,
                    index,
                    statement,
                    fallthrough,
                    instructions,
                );
            }
            if is_structured_statement(statement)
                && let Some(result) = self.lower_structured_statement(
                    id,
                    block,
                    index,
                    statement,
                    fallthrough,
                    std::mem::take(&mut instructions),
                )?
            {
                return Ok(result);
            }
            self.lower_statement(statement, &mut instructions)?;
            self.own_reassigned_owner(&block.statements, index, &mut instructions);
            if terminates(instructions.last()) {
                break;
            }
        }
        Ok(self.finish_block(id, block.span, fallthrough, instructions))
    }

    fn finish_block(
        &mut self,
        id: BackendBlockId,
        span: SourceSpan,
        fallthrough: Option<BackendBlockId>,
        mut instructions: Vec<BackendInstruction>,
    ) -> BackendBlock {
        if !terminates(instructions.last())
            && let Some(target) = fallthrough
        {
            self.emit_fallthrough_cleanup(Some(target), &mut instructions);
            self.block_exit_bindings.insert(id, self.provider.snapshot_bindings());
            instructions.push(BackendInstruction::Jump { target, arguments: Vec::new(), span });
        } else if !terminates(instructions.last()) && self.implicit_unit_return {
            self.emit_fallthrough_cleanup(None, &mut instructions);
            self.provider.append_parameter_writebacks(&mut instructions);
            instructions.push(BackendInstruction::Return { value: None, span });
        }
        BackendBlock { parameters: Vec::new(), id, instructions }
    }

    /// Ends every open scope that a fallthrough to `target` leaves, innermost
    /// first: the scopes lowered with that fallthrough. A scope that the
    /// lowering opened twice under one span ends once.
    pub(super) fn emit_fallthrough_cleanup(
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

    pub(super) fn lower_statement(
        &mut self,
        statement: &Stmt,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        match statement {
            Stmt::OwnerDecl { name, ty, initializer, span, .. } => {
                let value = self.provider.lower_expression(initializer, instructions)?;
                self.provider.bind_owner(name, value, ty.as_deref(), *span, instructions)?;
            }
            Stmt::Assignment { target, value, span } => {
                self.lower_assignment(target, value, *span, instructions)?;
            }
            Stmt::CompoundAssignment { target, operator, value, span } => {
                self.lower_compound_assignment(target, *operator, value, *span, instructions)?;
            }
            Stmt::Return { value, span } => {
                let Some(expression) = value else {
                    self.provider.emit_return_cleanup(*span, instructions)?;
                    self.provider.append_parameter_writebacks(instructions);
                    instructions.push(BackendInstruction::Return { value: None, span: *span });
                    return Ok(());
                };
                if let Some(failure) = self.provider.failure_for(expression)? {
                    self.provider.emit_return_cleanup(*span, instructions)?;
                    self.provider.append_parameter_writebacks(instructions);
                    instructions.push(BackendInstruction::Fail { failure, span: *span });
                } else {
                    let value = self.provider.lower_expression(expression, instructions)?;
                    let value = self.provider.coerce_return_value(value, *span, instructions)?;
                    self.provider.emit_return_cleanup(*span, instructions)?;
                    self.provider.append_parameter_writebacks(instructions);
                    instructions
                        .push(BackendInstruction::Return { value: Some(value), span: *span });
                }
            }
            Stmt::Expression { expression, span } => {
                lower_expression_statement(self.provider, expression, *span, instructions)?;
            }
            Stmt::Break { span } | Stmt::Continue { span } => {
                self.lower_loop_control(statement, *span, instructions)?;
            }
            Stmt::Drop { name, span } => {
                self.provider.drop_binding(name, *span, instructions)?;
            }
            _ => return Err(unsupported(statement_span(statement), unsupported_name(statement))),
        }
        Ok(())
    }

    fn lower_loop_control(
        &mut self,
        statement: &Stmt,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        let Some(targets) = self.loop_targets.last().cloned() else {
            return Err(unsupported(span, "loop control"));
        };
        let kind = if matches!(statement, Stmt::Continue { .. }) {
            LoopExitKind::Continue
        } else {
            LoopExitKind::Break
        };
        self.provider.emit_loop_cleanup(span, kind.clone(), instructions)?;
        let (target, names) = if kind == LoopExitKind::Continue {
            (targets.continue_target, targets.continue_values)
        } else {
            (targets.break_target, targets.break_values)
        };
        let arguments = self.loop_edge_arguments(&names, span)?;
        instructions.push(BackendInstruction::Jump { target, arguments, span });
        Ok(())
    }

    pub(super) fn loop_edge_arguments(
        &mut self,
        names: &[String],
        span: SourceSpan,
    ) -> Result<Vec<BackendEdgeArgument>, BackendContractError> {
        names
            .iter()
            .map(|name| {
                let expression = Expr::Identifier { name: name.clone(), span };
                let value = self.provider.lower_expression(&expression, &mut Vec::new())?;
                let ty = self
                    .provider
                    .value_type(value)
                    .ok_or_else(|| unsupported(span, "loop binding has no value type"))?;
                Ok(BackendEdgeArgument { value, ty, span })
            })
            .collect()
    }

    fn lower_assignment(
        &mut self,
        target: &Place,
        value: &Expr,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        match target {
            Place::Binding { name, .. } => {
                if matches!(value, Expr::StructLit { .. }) {
                    return self.provider.assign_aggregate_owner(name, value, span, instructions);
                }
                let value = self.provider.lower_expression(value, instructions)?;
                self.provider.assign_owner(name, value, span, instructions)
            }
            Place::Field { object, field, .. } => {
                self.provider.assign_field(&object.to_expr(), field, value, span, instructions)
            }
            Place::Index { target, index, .. } => {
                self.provider.assign_index(&target.to_expr(), index, value, span, instructions)
            }
        }
    }

    fn lower_compound_assignment(
        &mut self,
        target: &Place,
        operator: CompoundAssignmentOp,
        value: &Expr,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        let Place::Binding { name, span: target_span } = target else {
            let Place::Index { target, index, .. } = target else {
                let Place::Field { object, field, .. } = target else {
                    return Err(unsupported(span, "compound assignment target"));
                };
                return self.provider.compound_assign_field(
                    &object.to_expr(),
                    field,
                    operator,
                    value,
                    span,
                    instructions,
                );
            };
            return self.provider.compound_assign_index(
                &target.to_expr(),
                index,
                operator,
                value,
                span,
                instructions,
            );
        };
        let current = self.provider.lower_expression(
            &Place::Binding { name: name.clone(), span: *target_span }.to_expr(),
            instructions,
        )?;
        let value = self.provider.lower_expression(value, instructions)?;
        let operation = BackendIntegerBinaryOp::from_compound(operator);
        let result =
            self.provider.lower_integer_binary(operation, current, value, span, instructions)?;
        self.provider.assign_owner(name, result, span, instructions)
    }
}

pub(super) fn is_structured_statement(statement: &Stmt) -> bool {
    matches!(
        statement,
        Stmt::Loop(_)
            | Stmt::ForRange { .. }
            | Stmt::ForArray { .. }
            | Stmt::Block(_)
            | Stmt::If { .. }
            | Stmt::OwnerDecl { initializer: Expr::If { .. }, .. }
            | Stmt::Return { value: Some(Expr::If { .. }), .. }
            | Stmt::Return { value: Some(Expr::Case { .. }), .. }
            | Stmt::Expression { expression: Expr::Case { .. }, .. }
            | Stmt::OwnerDecl { initializer: Expr::Case { .. }, .. }
            | Stmt::Assignment { value: Expr::Case { .. }, .. }
    )
}

pub(super) fn is_case_condition(statement: &Stmt) -> bool {
    matches!(statement, Stmt::If { condition: Expr::Case { .. }, .. })
}

fn is_try_statement(statement: &Stmt) -> bool {
    matches!(
        statement,
        Stmt::OwnerDecl { initializer: Expr::Try { .. }, .. }
            | Stmt::Assignment { value: Expr::Try { .. }, .. }
            | Stmt::Return { value: Some(Expr::Try { .. }), .. }
            | Stmt::Expression { expression: Expr::Try { .. }, .. }
    )
}
