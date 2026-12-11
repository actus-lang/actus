use std::collections::BTreeMap;

use super::super::super::super::BackendBlockParameter;
use super::super::super::contract::unsupported;
use super::super::super::{
    BackendBlock, BackendBlockId, BackendContractError, BackendEdgeArgument,
    BackendExpressionProvider, BackendInstruction, BackendValueId, BodyLowering,
};
use crate::ast::{Block, Expr};
use crate::codegen::BackendValueType;
use crate::lexer::SourceSpan;

use super::super::super::loops::CarriedBinding;
use super::super::super::loops::carried::collect_case_branch_names;
use super::arms::CaseValueArm;

pub(super) struct CaseBranchValue {
    block: BackendBlockId,
    pub(super) value: BackendValueId,
    carried_values: Vec<BackendValueId>,
}

pub(super) struct CaseOwnerBranches {
    pub(super) merge_id: BackendBlockId,
    pub(super) branch_values: Vec<CaseBranchValue>,
    pub(super) current_id: BackendBlockId,
    pub(super) entry_instructions: Option<Vec<BackendInstruction>>,
    pub(super) instructions: Vec<BackendInstruction>,
}

pub(in crate::codegen::body) struct CaseOwnerInput<'a> {
    pub(in crate::codegen::body) id: BackendBlockId,
    pub(in crate::codegen::body) block: &'a Block,
    pub(in crate::codegen::body) index: usize,
    pub(in crate::codegen::body) name: &'a str,
    pub(in crate::codegen::body) declared_type: Option<&'a str>,
    pub(in crate::codegen::body) expression: &'a Expr,
    pub(in crate::codegen::body) span: SourceSpan,
    pub(in crate::codegen::body) fallthrough: Option<BackendBlockId>,
    pub(in crate::codegen::body) instructions: Vec<BackendInstruction>,
}

struct CaseOwnerContinuationInput<'a> {
    name: &'a str,
    declared_type: Option<&'a str>,
    block: &'a Block,
    index: usize,
    fallthrough: Option<BackendBlockId>,
    merge_id: BackendBlockId,
    result_type: BackendValueType,
    branch_values: &'a mut [CaseBranchValue],
    carried: &'a [CarriedBinding],
    span: SourceSpan,
}

pub(super) struct CaseOwnerBranchesInput<'a> {
    pub(super) id: BackendBlockId,
    pub(super) mode: crate::ast::CaseMode,
    pub(super) subject: &'a Expr,
    pub(super) branches: &'a [crate::ast::CaseBranch],
    pub(super) span: SourceSpan,
    pub(super) carried: &'a [CarriedBinding],
    pub(super) initial_values: &'a BTreeMap<String, BackendValueId>,
    pub(super) instructions: Vec<BackendInstruction>,
}

struct CaseOwnerBranchInput<'a> {
    subject: &'a Expr,
    branch: &'a crate::ast::CaseBranch,
    index: usize,
    branch_count: usize,
    mode: crate::ast::CaseMode,
    span: SourceSpan,
    instructions: &'a mut Vec<BackendInstruction>,
}

type CaseOwnerBranchResult = (
    BackendBlock,
    Option<(BackendBlockId, BackendValueId)>,
    Option<BackendBlockId>,
    BackendBlockId,
);

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    pub(in crate::codegen::body) fn lower_case_owner(
        &mut self,
        input: CaseOwnerInput<'_>,
    ) -> Result<BackendBlock, BackendContractError> {
        let CaseOwnerInput {
            id,
            block,
            index,
            name,
            declared_type,
            expression,
            span,
            fallthrough,
            instructions,
        } = input;
        let Expr::Case { mode, subject, branches, .. } = expression else {
            return Err(unsupported(span, "enum case value expected"));
        };
        let carried = self.collect_case_carried_bindings(branches);
        let initial_values = self.case_owner_initial_values(&carried);
        let CaseOwnerBranches {
            merge_id,
            mut branch_values,
            current_id,
            entry_instructions,
            mut instructions,
        } = self.lower_case_owner_branches(CaseOwnerBranchesInput {
            id,
            mode: *mode,
            subject,
            branches,
            span,
            carried: &carried,
            initial_values: &initial_values,
            instructions,
        })?;
        let result_type = self.case_result_type(&branch_values, span)?;
        let continuation_block =
            self.lower_case_owner_continuation(CaseOwnerContinuationInput {
                name,
                declared_type,
                block,
                index,
                fallthrough,
                merge_id,
                result_type,
                branch_values: &mut branch_values,
                carried: &carried,
                span,
            })?;
        self.blocks.push(continuation_block);
        self.attach_case_value_branches(branch_values, merge_id, result_type, &carried, span)?;
        if let Some(entry_instructions) = entry_instructions {
            self.blocks.push(BackendBlock { parameters: Vec::new(), id: current_id, instructions });
            instructions = entry_instructions;
        }
        Ok(BackendBlock { parameters: Vec::new(), id, instructions })
    }

    /// Whether every branch value is a literal constant of its branch block.
    fn are_literal_values(&self, branch_values: &[CaseBranchValue]) -> bool {
        branch_values.iter().all(|branch| {
            self.provider.is_literal_typed(branch.value)
                || self.blocks.iter().any(|block| {
                block.id == branch.block
                    && block.instructions.iter().any(|instruction| {
                        matches!(instruction, BackendInstruction::Constant { result, .. } if *result == branch.value)
                    })
            })
        })
    }

    fn lower_case_owner_continuation(
        &mut self,
        input: CaseOwnerContinuationInput<'_>,
    ) -> Result<BackendBlock, BackendContractError> {
        let CaseOwnerContinuationInput {
            name,
            declared_type,
            block,
            index,
            fallthrough,
            merge_id,
            result_type,
            branch_values,
            carried,
            span,
        } = input;
        self.hand_over_case_arm_blocks(branch_values, span);
        let result = self.provider.allocate_value(result_type);
        if let Some(source) = branch_values.first().map(|branch| branch.value) {
            self.provider.copy_value_metadata(source, result);
        }
        // The merge owns the heap block of a large aggregate when every arm
        // hands it a block of its own.
        if branch_values.iter().all(|branch| self.provider.owns_heap_block(branch.value)) {
            self.provider.remember_owned_heap_block(result);
        }
        // Only unsuffixed literals gave the branch values their integer type.
        if self.are_literal_values(branch_values)
            && matches!(result_type, BackendValueType::Integer { .. })
        {
            self.provider.mark_literal_typed(result);
        }
        let carried_values = carried
            .iter()
            .map(|binding| self.provider.allocate_value(binding.ty))
            .collect::<Vec<_>>();
        for (binding, value) in carried.iter().zip(&carried_values) {
            self.bind_carried_value(binding, *value);
        }
        let mut merge_instructions = Vec::new();
        self.provider.bind_owner(name, result, declared_type, span, &mut merge_instructions)?;
        self.own_reassigned_owner(&block.statements, index, &mut merge_instructions);
        let continuation =
            Block { statements: block.statements[index + 1..].to_vec(), span: block.span };
        let mut continuation_block =
            self.lower_block_in_scope(merge_id, &continuation, fallthrough)?;
        let mut parameters = vec![BackendBlockParameter { value: result, ty: result_type, span }];
        parameters.extend(
            carried_values.iter().zip(carried).map(|(value, binding)| BackendBlockParameter {
                value: *value,
                ty: binding.ty,
                span,
            }),
        );
        continuation_block.parameters = parameters;
        continuation_block.instructions.splice(0..0, merge_instructions);
        Ok(continuation_block)
    }

    pub(super) fn attach_case_value_branches(
        &mut self,
        branch_values: Vec<CaseBranchValue>,
        merge_id: BackendBlockId,
        result_type: BackendValueType,
        carried: &[CarriedBinding],
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        for branch in branch_values {
            let branch_id = branch.block;
            let value = branch.value;
            let value_type = self
                .provider
                .value_type(value)
                .ok_or_else(|| unsupported(span, "case branch type is unavailable"))?;
            if value_type != result_type {
                return Err(unsupported(span, "case branches have different value types"));
            }
            if branch.carried_values.len() != carried.len() {
                return Err(unsupported(span, "case carried values have inconsistent arity"));
            }
            let mut arguments = vec![BackendEdgeArgument { value, ty: result_type, span }];
            for (binding, carried_value) in carried.iter().zip(branch.carried_values) {
                let carried_type = self
                    .provider
                    .value_type(carried_value)
                    .ok_or_else(|| unsupported(span, "case carried value type is unavailable"))?;
                if carried_type != binding.ty {
                    return Err(unsupported(span, "case carried values have different types"));
                }
                arguments.push(BackendEdgeArgument { value: carried_value, ty: binding.ty, span });
            }
            if let Some(branch) = self.blocks.iter_mut().find(|candidate| candidate.id == branch_id)
            {
                branch.instructions.push(BackendInstruction::Jump {
                    target: merge_id,
                    arguments,
                    span,
                });
            }
        }
        Ok(())
    }

    pub(super) fn lower_case_owner_branches(
        &mut self,
        input: CaseOwnerBranchesInput<'_>,
    ) -> Result<CaseOwnerBranches, BackendContractError> {
        let CaseOwnerBranchesInput {
            id,
            mode,
            subject,
            branches,
            span,
            carried,
            initial_values,
            mut instructions,
        } = input;
        let merge_id = self.allocate_block();
        let mut branch_values = Vec::new();
        let mut current_id = id;
        let mut entry_instructions = None;
        for (index, branch) in branches.iter().enumerate() {
            for (name, value) in initial_values {
                self.provider.set_binding_value(name, *value);
            }
            let (matched, branch_value, following_id, else_id) =
                self.lower_case_owner_branch(CaseOwnerBranchInput {
                    subject,
                    branch,
                    index,
                    branch_count: branches.len(),
                    mode,
                    span,
                    instructions: &mut instructions,
                })?;
            if let Some((value_block, value)) = branch_value {
                let carried_values = carried
                    .iter()
                    .map(|binding| {
                        self.provider.binding_value(&binding.name).unwrap_or(binding.value)
                    })
                    .collect::<Vec<_>>();
                branch_values.push(CaseBranchValue { block: value_block, value, carried_values });
            }
            self.blocks.push(matched);
            self.advance_case_owner_branch(
                following_id,
                &mut current_id,
                &mut entry_instructions,
                &mut instructions,
                else_id,
                span,
            );
        }
        Ok(CaseOwnerBranches {
            merge_id,
            branch_values,
            current_id,
            entry_instructions,
            instructions,
        })
    }

    fn lower_case_owner_branch(
        &mut self,
        input: CaseOwnerBranchInput<'_>,
    ) -> Result<CaseOwnerBranchResult, BackendContractError> {
        let CaseOwnerBranchInput { subject, branch, index, branch_count, mode, span, instructions } =
            input;
        let matched_id = self.allocate_block();
        let is_last = index + 1 == branch_count;
        let following_id = (!is_last).then(|| self.allocate_block());
        let (subject_value, condition) =
            super::super::lower_case_condition(self, subject, branch, instructions)?;
        let else_id = following_id.unwrap_or_else(|| self.allocate_block());
        instructions.push(BackendInstruction::Branch {
            condition,
            then_block: matched_id,
            else_block: else_id,
            then_arguments: Vec::new(),
            else_arguments: Vec::new(),
            span: branch.span,
        });
        let (matched, branch_value) = self.lower_case_value_branch(
            CaseValueArm {
                id: matched_id,
                branch,
                mode,
                subject: subject_value,
                guard_failure: else_id,
            },
            span,
        )?;
        Ok((matched, branch_value, following_id, else_id))
    }
}

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    fn collect_case_carried_bindings(
        &self,
        branches: &[crate::ast::CaseBranch],
    ) -> Vec<CarriedBinding> {
        let mut names = Vec::new();
        let mut lent = Vec::new();
        collect_case_branch_names(branches, &mut names, &mut lent);
        names.extend(self.scalar_names(lent));
        names.sort();
        names.dedup();
        names
            .into_iter()
            .filter_map(|name| {
                let value = self.provider.binding_value(&name)?;
                let ty = self.provider.value_type(value)?;
                Some(CarriedBinding {
                    name,
                    value,
                    ty,
                    nominal_type: self.provider.nominal_type(value),
                    owns_heap_block: self.provider.owns_heap_block(value),
                })
            })
            .collect::<Vec<_>>()
    }

    /// Gives every branch of a `case` value a heap block of its own when one
    /// branch hands over a block; the copy runs at the end of the branch's
    /// block, before its jump to the merge.
    /// REQ-CG-0028
    fn hand_over_case_arm_blocks(
        &mut self,
        branch_values: &mut [CaseBranchValue],
        span: SourceSpan,
    ) {
        let mut branches = branch_values.iter_mut().collect::<Vec<_>>();
        let mut arms = Vec::with_capacity(branches.len());
        for block in &mut self.blocks {
            if let Some(index) = branches.iter().position(|branch| branch.block == block.id) {
                arms.push((&mut block.instructions, &mut branches.swap_remove(index).value));
            }
        }
        super::super::super::value::hand_over_arm_blocks(self.provider, arms, span);
    }
}
