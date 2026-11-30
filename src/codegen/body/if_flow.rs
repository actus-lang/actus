// Conditional control-flow lowering for body blocks.

use super::contract::{ensure_jump, terminates_without_continuation, unsupported};
use super::loops;
use super::loops::carried::{
    collect_assignment_names, collect_else_assignment_names, collect_else_ins_argument_names,
    collect_ins_argument_names,
};
use super::{
    BackendBlock, BackendBlockId, BackendBlockParameter, BackendContractError, BackendEdgeArgument,
    BackendInstruction, BackendValueId, BodyLowering,
};
use crate::ast::{Block, Expr, IfBranch};
use crate::lexer::SourceSpan;
use std::collections::BTreeMap;

impl<P: super::BackendExpressionProvider> BodyLowering<'_, P> {
    pub(super) fn lower_if(
        &mut self,
        condition: &Expr,
        then_branch: &Block,
        else_branch: Option<&IfBranch>,
        span: SourceSpan,
        continuation_id: BackendBlockId,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<IfLowering, BackendContractError> {
        let carried = self.collect_if_carried_bindings(then_branch, else_branch)?;
        let initial = carried
            .iter()
            .filter_map(|binding| {
                self.provider
                    .binding_value(&binding.name)
                    .map(|value| (binding.name.clone(), value))
            })
            .collect::<BTreeMap<_, _>>();
        let then_id = self.allocate_block();
        let else_id = self.allocate_block();
        self.lower_condition(condition, then_id, else_id, span, instructions)?;
        let (then_block, _then_values, then_terminates) =
            self.lower_if_then_with_edges(then_id, then_branch, continuation_id, &carried, span)?;
        self.blocks.push(then_block);
        self.reset_bindings(&initial);
        let (else_start, else_block, _else_values) =
            self.lower_if_else_with_edges(else_id, else_branch, continuation_id, &carried, span)?;
        let branches_terminate = then_terminates
            && !generated_blocks_reach_continuation(
                &self.blocks[else_start..],
                &else_block,
                continuation_id,
            )
            && terminates_without_continuation(else_block.instructions.last(), continuation_id);
        self.blocks.push(else_block);
        let parameters = self.allocate_if_parameters(&carried, span);
        Ok(IfLowering { terminates: branches_terminate, parameters })
    }

    fn lower_if_then_with_edges(
        &mut self,
        id: BackendBlockId,
        branch: &Block,
        continuation_id: BackendBlockId,
        carried: &[loops::CarriedBinding],
        span: SourceSpan,
    ) -> Result<(BackendBlock, BTreeMap<String, BackendValueId>, bool), BackendContractError> {
        let branch_start = self.blocks.len();
        let carries_outer_state = !self.loop_targets.is_empty();
        self.push_carried_scope(carried, carries_outer_state);
        let result = self.lower_if_then_branch(id, branch, continuation_id, carried, span);
        self.pop_carried_scope(carries_outer_state);
        let (mut then_block, values, terminates) = result?;
        let exit = self.block_exit_bindings.get(&then_block.id).cloned();
        replace_if_edge_arguments(
            &mut then_block,
            continuation_id,
            carried,
            &values,
            exit.as_ref(),
            span,
        );
        self.replace_generated_if_edges(branch_start, continuation_id, carried, &values, span);
        Ok((then_block, values, terminates))
    }

    fn lower_if_else_with_edges(
        &mut self,
        id: BackendBlockId,
        branch: Option<&IfBranch>,
        continuation_id: BackendBlockId,
        carried: &[loops::CarriedBinding],
        span: SourceSpan,
    ) -> Result<(usize, BackendBlock, BTreeMap<String, BackendValueId>), BackendContractError> {
        let else_start = self.blocks.len();
        let carries_outer_state = !self.loop_targets.is_empty();
        self.push_carried_scope(carried, carries_outer_state);
        let result = self.lower_if_else_block(id, branch, continuation_id, carried, span);
        self.pop_carried_scope(carries_outer_state);
        let else_block = result?;
        let values = self.current_carried_values(carried);
        self.replace_generated_if_edges(else_start, continuation_id, carried, &values, span);
        Ok((else_start, else_block, values))
    }

    fn push_carried_scope(&mut self, carried: &[loops::CarriedBinding], enabled: bool) {
        if enabled {
            self.carried_scopes.push(
                carried
                    .iter()
                    .filter(|binding| is_scalar_carried(binding.ty))
                    .map(|binding| binding.name.clone())
                    .collect(),
            );
        }
    }

    fn pop_carried_scope(&mut self, enabled: bool) {
        if enabled {
            self.carried_scopes.pop();
        }
    }

    fn reset_bindings(&mut self, bindings: &BTreeMap<String, BackendValueId>) {
        for (name, value) in bindings {
            self.provider.set_binding_value(name, *value);
        }
    }

    fn current_carried_values(
        &self,
        carried: &[loops::CarriedBinding],
    ) -> BTreeMap<String, BackendValueId> {
        carried
            .iter()
            .filter_map(|binding| {
                self.provider
                    .binding_value(&binding.name)
                    .map(|value| (binding.name.clone(), value))
            })
            .collect()
    }

    fn replace_generated_if_edges(
        &mut self,
        start: usize,
        continuation_id: BackendBlockId,
        carried: &[loops::CarriedBinding],
        values: &BTreeMap<String, BackendValueId>,
        span: SourceSpan,
    ) {
        for block in self.blocks.iter_mut().skip(start) {
            let exit = self.block_exit_bindings.get(&block.id);
            replace_if_edge_arguments(block, continuation_id, carried, values, exit, span);
        }
    }

    fn allocate_if_parameters(
        &mut self,
        carried: &[loops::CarriedBinding],
        span: SourceSpan,
    ) -> Vec<BackendBlockParameter> {
        carried
            .iter()
            .map(|binding| {
                let value = self.provider.allocate_value(binding.ty);
                self.provider.set_binding_value(&binding.name, value);
                if let Some(type_name) = &binding.nominal_type {
                    self.provider.remember_nominal_type(value, type_name.clone());
                }
                BackendBlockParameter { value, ty: binding.ty, span }
            })
            .collect()
    }

    fn lower_condition(
        &mut self,
        condition: &Expr,
        then_id: BackendBlockId,
        else_id: BackendBlockId,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        if let Expr::Binary { left, operator, right, .. } = condition
            && matches!(
                operator,
                crate::ast::BinaryOp::LogicalAnd | crate::ast::BinaryOp::LogicalOr
            )
        {
            let rhs_id = self.allocate_block();
            let (left_true, left_false) = match operator {
                crate::ast::BinaryOp::LogicalAnd => (rhs_id, else_id),
                crate::ast::BinaryOp::LogicalOr => (then_id, rhs_id),
                _ => unreachable!(),
            };
            self.lower_condition(left, left_true, left_false, span, instructions)?;
            let mut rhs_instructions = Vec::new();
            self.lower_condition(right, then_id, else_id, span, &mut rhs_instructions)?;
            self.blocks.push(BackendBlock {
                parameters: Vec::new(),
                id: rhs_id,
                instructions: rhs_instructions,
            });
            return Ok(());
        }
        let condition = self.provider.lower_expression(condition, instructions)?;
        instructions.push(BackendInstruction::Branch {
            condition,
            then_block: then_id,
            else_block: else_id,
            then_arguments: Vec::new(),
            else_arguments: Vec::new(),
            span,
        });
        Ok(())
    }

    fn lower_if_then_branch(
        &mut self,
        id: BackendBlockId,
        branch: &Block,
        continuation_id: BackendBlockId,
        carried: &[loops::CarriedBinding],
        span: SourceSpan,
    ) -> Result<(BackendBlock, BTreeMap<String, BackendValueId>, bool), BackendContractError> {
        let generated_start = self.blocks.len();
        let mut lowered = self.lower_block(id, branch, Some(continuation_id))?;
        let values = carried
            .iter()
            .filter_map(|binding| {
                self.provider
                    .binding_value(&binding.name)
                    .map(|value| (binding.name.clone(), value))
            })
            .collect::<BTreeMap<_, _>>();
        let reaches_continuation = generated_blocks_reach_continuation(
            &self.blocks[generated_start..],
            &lowered,
            continuation_id,
        );
        let terminates = !reaches_continuation
            && terminates_without_continuation(lowered.instructions.last(), continuation_id);
        let exit = self.block_exit_bindings.get(&lowered.id).cloned();
        replace_if_edge_arguments(
            &mut lowered,
            continuation_id,
            carried,
            &values,
            exit.as_ref(),
            span,
        );
        Ok((lowered, values, terminates))
    }

    fn lower_if_else_block(
        &mut self,
        id: BackendBlockId,
        branch: Option<&IfBranch>,
        continuation_id: BackendBlockId,
        carried: &[loops::CarriedBinding],
        span: SourceSpan,
    ) -> Result<BackendBlock, BackendContractError> {
        let mut lowered = self.lower_if_else_branch(id, branch, continuation_id, span)?;
        lowered = ensure_jump(lowered, continuation_id, span);
        let values = carried
            .iter()
            .filter_map(|binding| {
                self.provider
                    .binding_value(&binding.name)
                    .map(|value| (binding.name.clone(), value))
            })
            .collect::<BTreeMap<_, _>>();
        let exit = self.block_exit_bindings.get(&lowered.id).cloned();
        replace_if_edge_arguments(
            &mut lowered,
            continuation_id,
            carried,
            &values,
            exit.as_ref(),
            span,
        );
        Ok(lowered)
    }

    fn lower_if_else_branch(
        &mut self,
        id: BackendBlockId,
        branch: Option<&IfBranch>,
        continuation_id: BackendBlockId,
        span: SourceSpan,
    ) -> Result<BackendBlock, BackendContractError> {
        match branch {
            None => Ok(BackendBlock { parameters: Vec::new(), id, instructions: Vec::new() }),
            Some(IfBranch::Block(block)) => self.lower_block(id, block, Some(continuation_id)),
            Some(IfBranch::ElseIf(nested)) => {
                let Expr::If { condition, then_branch, else_branch, span: nested_span } =
                    nested.as_ref()
                else {
                    return Err(unsupported(span, "else-if expression"));
                };
                let mut instructions = Vec::new();
                let _ = self.lower_if(
                    condition,
                    then_branch,
                    else_branch.as_ref(),
                    *nested_span,
                    continuation_id,
                    &mut instructions,
                )?;
                Ok(BackendBlock { parameters: Vec::new(), id, instructions })
            }
        }
    }

    /// The scalars and other participants that a branch of an `if` statement
    /// assigns or lends as `ins`, which its continuation block carries.
    /// REQ-CG-0010, BUG-0147
    fn collect_if_carried_bindings(
        &mut self,
        then_branch: &Block,
        else_branch: Option<&IfBranch>,
    ) -> Result<Vec<loops::CarriedBinding>, BackendContractError> {
        let mut names = Vec::new();
        collect_assignment_names(then_branch, &mut names);
        collect_else_assignment_names(else_branch, &mut names);
        let mut lent = Vec::new();
        collect_ins_argument_names(then_branch, &mut lent);
        collect_else_ins_argument_names(else_branch, &mut lent);
        names.extend(self.scalar_names(lent));
        for scope in &self.carried_scopes {
            names.extend(scope.iter().cloned());
        }
        names.sort();
        names.dedup();
        Ok(names
            .into_iter()
            .filter_map(|name| {
                let value = self.provider.binding_value(&name)?;
                let ty = self.provider.value_type(value)?;
                Some(loops::CarriedBinding {
                    name,
                    value,
                    ty,
                    nominal_type: self.provider.nominal_type(value),
                })
            })
            .collect())
    }

    pub(super) fn allocate_block(&mut self) -> BackendBlockId {
        let id = BackendBlockId(self.next_block);
        self.next_block += 1;
        id
    }
}

fn is_scalar_carried(ty: super::super::BackendValueType) -> bool {
    matches!(
        ty,
        super::super::BackendValueType::Bool | super::super::BackendValueType::Integer { .. }
    )
}

fn generated_blocks_reach_continuation(
    generated: &[BackendBlock],
    lowered: &BackendBlock,
    continuation: BackendBlockId,
) -> bool {
    generated
        .iter()
        .chain(std::iter::once(lowered))
        .any(|block| {
            block.instructions.iter().any(|instruction| {
                matches!(instruction, BackendInstruction::Jump { target, .. } if *target == continuation)
            })
        })
}

pub(super) struct IfLowering {
    pub(super) terminates: bool,
    pub(super) parameters: Vec<BackendBlockParameter>,
}

/// Gives every edge from `block` to the if continuation one argument per
/// carried binding: the binding's value where `block` falls through, or, for a
/// block without a recorded exit, the value at the end of the branch.
fn replace_if_edge_arguments(
    block: &mut BackendBlock,
    continuation: BackendBlockId,
    carried: &[loops::CarriedBinding],
    values: &BTreeMap<String, BackendValueId>,
    exit: Option<&BTreeMap<String, BackendValueId>>,
    span: SourceSpan,
) {
    let arguments = carried
        .iter()
        .filter_map(|binding| {
            exit.and_then(|exit| exit.get(&binding.name))
                .or_else(|| values.get(&binding.name))
                .map(|value| BackendEdgeArgument { value: *value, ty: binding.ty, span })
        })
        .collect::<Vec<_>>();
    loops::replace_jump_arguments_in_block(block, continuation, &arguments);
}
