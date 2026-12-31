use super::super::{
    BackendBlock, BackendBlockId, BackendContractError, BackendEdgeArgument, BackendFailure,
    BackendInstruction, BackendIntegerBinaryOp, BackendValueId,
};
use super::contract::{statement_span, unsupported, unsupported_name};
use super::provider::{BackendBodyProvider, BackendExpressionProvider};
use super::statements::lower_expression_statement;
use crate::ast::{CompoundAssignmentOp, Expr, Place, Stmt, VerbDecl};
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
/// Lowers the body of `verb` to blocks. REQ-OWN-0106, REQ-OWN-0107: a verb that returns nothing
/// has no `return` statement and ends a path that reaches the end of its body with a return
/// instruction of no value; a verb that returns a value leaves only through a `return` that
/// names the value (REQ-OWN-0108).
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
        open_scopes: Vec::new(),
        node_ids: verb.node_ids.clone(),
        implicit_unit_return: !crate::ast::returns_value(
            verb.return_type.as_ref().map(|result| &result.ty),
        ),
    };
    let entry = BackendBlockId(0);
    let entry_block = lowering.lower_block(entry, &verb.body, None)?;
    lowering.blocks.insert(0, entry_block);
    Ok(reached_blocks(lowering.blocks, entry))
}

/// The blocks that a path from the entry reaches, each before its successors
/// that no earlier block leads to.
fn reached_blocks(blocks: Vec<BackendBlock>, entry: BackendBlockId) -> Vec<BackendBlock> {
    let mut waiting = blocks.into_iter().map(|block| (block.id, block)).collect::<BTreeMap<_, _>>();
    let mut ordered = Vec::with_capacity(waiting.len());
    let mut next = vec![entry];
    while let Some(id) = next.pop() {
        let Some(block) = waiting.remove(&id) else { continue };
        match block.instructions.last() {
            Some(BackendInstruction::Branch { then_block, else_block, .. }) => {
                next.extend([*else_block, *then_block]);
            }
            Some(BackendInstruction::Jump { target, .. }) => next.push(*target),
            _ => {}
        }
        ordered.push(block);
    }
    ordered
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
    /// The open lexical scopes, innermost last, each with the block its
    /// fallthrough path jumps to (`None` for the verb body, which returns).
    /// Falling through to that block leaves the scope, so that is where its
    /// cleanup runs (ADR-0125).
    pub(super) open_scopes: Vec<(SourceSpan, Option<BackendBlockId>)>,
    /// REQ-CG-0048: the identities that follow those of the verb being
    /// lowered. The lowering works on its own copy of the body: a node that it
    /// adds to the copy, or makes to lower a part of a statement, takes its
    /// identity from here, so it is never the identity of a node of the verb.
    pub(super) node_ids: crate::ast::NodeIds,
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

    fn lower_unit_call(
        &mut self,
        call: &Expr,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        let Expr::Call { arguments, span, .. } = call else {
            return Err(unsupported(call.span(), "call"));
        };
        let values = arguments.iter().map(|argument| self.provider.value_for(&argument.expression));
        instructions.push(BackendInstruction::Call {
            arguments: values.collect::<Result<Vec<_>, _>>()?,
            callee: self.provider.callee_for(call)?,
            result: None,
            span: *span,
        });
        Ok(())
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

    /// Lowers one statement. REQ-CG-0057: the `return` of an instance that gives `Void` to the
    /// type parameter of its result evaluates the value and hands nothing over.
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
            Stmt::Assignment { target, value, span, .. } => {
                self.lower_assignment(target, value, *span, instructions)?;
            }
            Stmt::CompoundAssignment { target, operator, value, span, .. } => {
                self.lower_compound_assignment(target, *operator, value, *span, instructions)?;
            }
            Stmt::Return { value: expression, span, .. } => {
                if let Some(failure) = self.provider.failure_for(expression)? {
                    self.provider.emit_return_cleanup(*span, instructions)?;
                    self.provider.append_parameter_writebacks(instructions);
                    instructions.push(BackendInstruction::Fail { failure, span: *span });
                } else {
                    let value = self.provider.lower_expression(expression, instructions)?;
                    let value = self.provider.coerce_return_value(value, *span, instructions)?;
                    self.provider.emit_return_cleanup(*span, instructions)?;
                    self.provider.append_parameter_writebacks(instructions);
                    let value = (!self.returns_unit()).then_some(value);
                    instructions.push(BackendInstruction::Return { value, span: *span });
                }
            }
            Stmt::Expression { expression, span, .. } => {
                lower_expression_statement(self.provider, expression, *span, instructions)?;
            }
            Stmt::Break { span, .. } | Stmt::Continue { span, .. } => {
                self.lower_loop_control(statement, *span, instructions)?;
            }
            Stmt::Drop { name, span, .. } => {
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
                let id = self.node_ids.fresh();
                let expression = Expr::Identifier { name: name.clone(), span, id };
                let value = self.provider.lower_expression(&expression, &mut Vec::new())?;
                let ty = self
                    .provider
                    .value_type(value)
                    .ok_or_else(|| unsupported(span, "loop binding has no value type"))?;
                Ok(BackendEdgeArgument { value, ty, span })
            })
            .collect()
    }

    /// The value is evaluated before the place is taken, which is when an index outside it stops
    /// the program. What the indexes of the place do was settled before the value.
    /// REQ-CG-0038, REQ-CG-0039
    fn lower_assignment(
        &mut self,
        target: &Place,
        value: &Expr,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        if self.provider.refill_arena(target, value, span, instructions)? {
            return Ok(());
        }
        if let Place::Binding { name, .. } = target
            && matches!(value, Expr::StructLit { .. })
        {
            return self.provider.assign_aggregate_owner(name, value, span, instructions);
        }
        let value = self.provider.lower_expression(value, instructions)?;
        match target {
            Place::Binding { name, .. } => {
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
        let Place::Binding { name, .. } = target else {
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
        let current = self.provider.lower_expression(&target.to_expr(), instructions)?;
        let value = self.provider.lower_expression(value, instructions)?;
        let operation = BackendIntegerBinaryOp::from_compound(operator);
        let result =
            self.provider.lower_integer_binary(operation, current, value, span, instructions)?;
        self.provider.assign_owner(name, result, span, instructions)
    }
}
