// Structured loop lowering carries the explicit block, binding, and edge state
// required to preserve Actus control-flow contracts.
use std::collections::BTreeMap;

use super::super::super::{
    BackendBlock, BackendBlockId, BackendBlockParameter, BackendContractError, BackendEdgeArgument,
    BackendInstruction, BackendIntegerBinaryOp, BackendIntegerCompareOp, BackendValueId,
    BackendValueType,
};
use super::super::contract::unsupported;
use super::super::statement_blocks::OpenBlock;
use super::super::{BodyLowering, LoopTargets};
use super::carried::{
    collect_assignment_names, collect_ins_argument_names, index_type_signed, is_loop_carried_type,
};
use crate::ast::{Block, Expr, ForBinding, Stmt};
use crate::lexer::SourceSpan;

use super::range_setup::{CountTypes, RangeBodyInput, RangeSetup};
use super::state::{CarriedBinding, LoopValues};
use super::storage::HeaderStorage;

impl<P: super::super::BackendExpressionProvider> BodyLowering<'_, P> {
    /// Lowers a loop over an array as a loop over its indexes, from zero to its capacity.
    /// REQ-CG-0048: the two bounds are not written in the verb, so they take identities that
    /// follow those of the verb.
    pub(in crate::codegen::body) fn lower_for_array_statement(
        &mut self,
        open: &mut OpenBlock,
        statement: &Stmt,
    ) -> Result<(), BackendContractError> {
        let Stmt::ForArray { binding, collection, body, span, .. } = statement else {
            return Err(unsupported(SourceSpan::new(0, 0), "for loop"));
        };
        let span = *span;
        if !self.provider.supports_array_loops() {
            return Err(unsupported(span, "array loop"));
        }
        let collection_value = self.provider.lower_expression(collection, open.instructions())?;
        let capacity = self.provider.array_capacity(collection_value, span)?;
        let entry = self.provider.snapshot_bindings();
        let setup = self.prepare_array_loop(binding, capacity, body, span, open.instructions())?;
        self.lower_range(open, (binding, body, span), entry, setup)
    }

    pub(in crate::codegen::body) fn lower_for_range_statement(
        &mut self,
        open: &mut OpenBlock,
        statement: &Stmt,
    ) -> Result<(), BackendContractError> {
        let Stmt::ForRange { binding, start, end, body, span, .. } = statement else {
            return Err(unsupported(SourceSpan::new(0, 0), "for loop"));
        };
        let entry = self.provider.snapshot_bindings();
        let setup =
            self.prepare_range_loop(binding, (start, end), body, *span, open.instructions())?;
        self.lower_range(open, (binding, body, *span), entry, setup)
    }

    fn lower_range(
        &mut self,
        open: &mut OpenBlock,
        (binding, body, span): (&ForBinding, &Block, SourceSpan),
        entry: BTreeMap<String, BackendValueId>,
        setup: RangeSetup,
    ) -> Result<(), BackendContractError> {
        let RangeSetup { types, end_value, carried, ids, blocks } = setup;
        let storage = self.copy_carried_storage(&carried, &ids.header_carried, span);
        let header = header_block(blocks, &ids, end_value, types.counter, &carried, storage, span);
        let nested_block_start = self.blocks.len();
        let body = self.lower_range_body(RangeBodyInput {
            body_id: blocks.body,
            increment_id: blocks.increment,
            continuation_id: blocks.continuation,
            binding,
            types,
            body,
            ids: &ids,
            carried: &carried,
            span,
        })?;
        let increment = increment_block(blocks, &ids, types, &carried, span);
        self.bind_loop_exit(&entry, &carried, &ids.exit_carried);
        let parameters = ids
            .exit_carried
            .iter()
            .zip(&carried)
            .map(|(value, binding)| BackendBlockParameter { value: *value, ty: binding.ty, span })
            .collect();
        // Emit the enclosing preheader and body before blocks created by a
        // nested loop. Their instructions define the values consumed by the
        // nested header comparisons.
        self.blocks.insert(nested_block_start, header);
        self.blocks.insert(nested_block_start + 1, body);
        self.blocks.push(increment);
        self.go_on_in(open, blocks.continuation, parameters, Vec::new());
        Ok(())
    }

    pub(in crate::codegen::body) fn allocate_loop_values(
        &mut self,
        CountTypes { index, counter }: CountTypes,
        carried: &[CarriedBinding],
    ) -> LoopValues {
        LoopValues {
            header: self.provider.allocate_value(counter),
            body: self.provider.allocate_value(counter),
            index: (index != counter).then(|| self.provider.allocate_value(index)),
            increment: self.provider.allocate_value(index),
            counted: (index != counter).then(|| self.provider.allocate_value(counter)),
            one: self.provider.allocate_value(counter),
            next: self.provider.allocate_value(counter),
            condition: self.provider.allocate_value(BackendValueType::Bool),
            header_carried: carried
                .iter()
                .map(|binding| self.provider.allocate_value(binding.ty))
                .collect(),
            body_carried: carried
                .iter()
                .map(|binding| self.provider.allocate_value(binding.ty))
                .collect(),
            increment_carried: carried
                .iter()
                .map(|binding| self.provider.allocate_value(binding.ty))
                .collect(),
            exit_carried: carried
                .iter()
                .map(|binding| self.provider.allocate_value(binding.ty))
                .collect(),
        }
    }

    /// The bindings that `body` assigns, and the scalars and boxes that it
    /// lends as `ins`, with their values before the loop; the loop carries
    /// each of them to its exit. Any other participant that is lent stays
    /// where it is held, as it does in the branch of a conditional.
    /// REQ-CG-0023
    pub(in crate::codegen::body) fn collect_carried_bindings(
        &mut self,
        body: &Block,
        span: SourceSpan,
    ) -> Result<Vec<CarriedBinding>, BackendContractError> {
        let mut names = Vec::new();
        collect_assignment_names(body, &mut names);
        let mut lent = Vec::new();
        collect_ins_argument_names(body, &mut lent);
        names.extend(self.scalar_names(lent));
        names.sort();
        names.dedup();
        names
            .into_iter()
            .filter_map(|name| {
                let id = self.node_ids.fresh();
                let expression = Expr::Identifier { name: name.clone(), span, id };
                let value = self.provider.lower_expression(&expression, &mut Vec::new()).ok()?;
                let ty = self.provider.value_type(value)?;
                if !is_loop_carried_type(ty) {
                    return None;
                }
                Some(Ok(CarriedBinding {
                    name,
                    value,
                    ty,
                    nominal_type: self.provider.nominal_type(value),
                    owns_heap_block: self.provider.owns_heap_block(value),
                }))
            })
            .collect()
    }

    pub(in crate::codegen::body) fn allocate_loop_blocks(&mut self) -> LoopBlocks {
        LoopBlocks {
            header: self.allocate_block(),
            body: self.allocate_block(),
            increment: self.allocate_block(),
            continuation: self.allocate_block(),
        }
    }

    fn lower_range_body(
        &mut self,
        input: RangeBodyInput<'_>,
    ) -> Result<BackendBlock, BackendContractError> {
        let RangeBodyInput {
            body_id,
            increment_id,
            continuation_id,
            binding,
            body,
            ids,
            carried,
            span,
            ..
        } = input;
        self.push_range_targets(increment_id, continuation_id, binding, carried);
        self.provider.enter_loop();
        self.bind_carried_values(carried, &ids.body_carried);
        self.provider.enter_scope(body.span);
        let mut prefix = self.bind_range_index(binding, ids, input.types)?;
        let nested_block_start = self.blocks.len();
        self.open_scopes.push((body.span, Some(increment_id)));
        let result = self.lower_block_in_scope(body_id, body, Some(increment_id));
        self.open_scopes.pop();
        let mut lowered = match result {
            Ok(block) => block,
            Err(error) => {
                let mut discarded = Vec::new();
                let _ = self.provider.exit_scope(body.span, &mut discarded);
                self.provider.exit_loop();
                self.loop_targets.pop();
                return Err(error);
            }
        };
        let continue_names = std::iter::once(binding.name.clone())
            .chain(carried.iter().map(|binding| binding.name.clone()))
            .collect::<Vec<_>>();
        let continue_arguments = self.loop_edge_arguments(&continue_names, span)?;
        self.provider.exit_scope(body.span, &mut lowered.instructions)?;
        self.provider.exit_loop();
        self.loop_targets.pop();
        prefix.append(&mut lowered.instructions);
        lowered.instructions = prefix;
        let mut lowered = replace_jump_arguments(lowered, increment_id, continue_arguments.clone());
        for block in self.blocks.iter_mut().skip(nested_block_start) {
            replace_jump_arguments_in_block(block, increment_id, &continue_arguments);
        }
        lowered.parameters = body_parameters(ids.body, input.types.counter, ids, carried, span);
        Ok(lowered)
    }

    /// Binds the index of a loop to the number that the body counts, in the type of the binding.
    /// REQ-TYPE-0074
    fn bind_range_index(
        &mut self,
        binding: &ForBinding,
        ids: &LoopValues,
        CountTypes { index: index_type, counter }: CountTypes,
    ) -> Result<Vec<BackendInstruction>, BackendContractError> {
        let mut prefix = Vec::new();
        if let Some(index) = ids.index {
            prefix.push(converted(index, (ids.body, counter), index_type, binding.span));
        }
        self.provider.bind_owner(
            &binding.name,
            ids.index.unwrap_or(ids.body),
            binding.ty.as_deref(),
            binding.span,
            &mut prefix,
        )?;
        Ok(prefix)
    }

    /// Binds each carried binding to its loop value inside the body.
    fn bind_carried_values(&mut self, carried: &[CarriedBinding], values: &[BackendValueId]) {
        for (binding, value) in carried.iter().zip(values) {
            self.bind_carried_value(binding, *value);
        }
    }

    fn push_range_targets(
        &mut self,
        increment_id: BackendBlockId,
        continuation_id: BackendBlockId,
        binding: &ForBinding,
        carried: &[CarriedBinding],
    ) {
        self.loop_targets.push(LoopTargets {
            continue_target: increment_id,
            break_target: continuation_id,
            continue_values: std::iter::once(binding.name.clone())
                .chain(carried.iter().map(|binding| binding.name.clone()))
                .collect(),
            break_values: carried.iter().map(|binding| binding.name.clone()).collect(),
        });
    }
}

#[derive(Clone, Copy)]
pub(in crate::codegen::body) struct LoopBlocks {
    pub(super) header: BackendBlockId,
    body: BackendBlockId,
    increment: BackendBlockId,
    continuation: BackendBlockId,
}

pub(in crate::codegen::body) fn initial_loop_arguments(
    start: BackendValueId,
    index_type: BackendValueType,
    carried: &[CarriedBinding],
    span: SourceSpan,
) -> Vec<BackendEdgeArgument> {
    std::iter::once(BackendEdgeArgument { value: start, ty: index_type, span })
        .chain(carried.iter().map(|binding| BackendEdgeArgument {
            value: binding.value,
            ty: binding.ty,
            span,
        }))
        .collect()
}

fn body_parameters(
    index: BackendValueId,
    index_type: BackendValueType,
    ids: &LoopValues,
    carried: &[CarriedBinding],
    span: SourceSpan,
) -> Vec<BackendBlockParameter> {
    std::iter::once(BackendBlockParameter { value: index, ty: index_type, span })
        .chain(ids.body_carried.iter().zip(carried).map(|(value, binding)| BackendBlockParameter {
            value: *value,
            ty: binding.ty,
            span,
        }))
        .collect()
}

/// The header of a range loop: it copies the carried aggregates and enums
/// into its own storage and passes them to the body or, once the index has
/// reached the end, to the exit.
/// REQ-CG-0023
fn header_block(
    blocks: LoopBlocks,
    ids: &LoopValues,
    end_value: BackendValueId,
    index_type: BackendValueType,
    carried: &[CarriedBinding],
    storage: HeaderStorage,
    span: SourceSpan,
) -> BackendBlock {
    let HeaderStorage { mut instructions, values } = storage;
    let carried_arguments = || {
        values.iter().zip(carried).map(|(value, binding)| BackendEdgeArgument {
            value: *value,
            ty: binding.ty,
            span,
        })
    };
    let index = BackendEdgeArgument { value: ids.header, ty: index_type, span };
    instructions.push(BackendInstruction::IntegerCompare {
        result: ids.condition,
        operation: BackendIntegerCompareOp::LessThan,
        left: ids.header,
        right: end_value,
        signed: index_type_signed(index_type),
        span,
    });
    instructions.push(BackendInstruction::Branch {
        condition: ids.condition,
        then_block: blocks.body,
        else_block: blocks.continuation,
        then_arguments: std::iter::once(index).chain(carried_arguments()).collect(),
        else_arguments: carried_arguments().collect(),
        span,
    });
    let parameters = std::iter::once((ids.header, index_type))
        .chain(ids.header_carried.iter().zip(carried).map(|(value, binding)| (*value, binding.ty)))
        .map(|(value, ty)| BackendBlockParameter { value, ty, span })
        .collect();
    BackendBlock { id: blocks.header, parameters, instructions }
}

fn increment_block(
    blocks: LoopBlocks,
    values: &LoopValues,
    CountTypes { index, counter }: CountTypes,
    carried: &[CarriedBinding],
    span: SourceSpan,
) -> BackendBlock {
    let parameters =
        std::iter::once(BackendBlockParameter { value: values.increment, ty: index, span })
            .chain(values.increment_carried.iter().zip(carried).map(|(value, binding)| {
                BackendBlockParameter { value: *value, ty: binding.ty, span }
            }))
            .collect();
    let arguments =
        std::iter::once(BackendEdgeArgument { value: values.next, ty: counter, span })
            .chain(values.increment_carried.iter().zip(carried).map(|(value, binding)| {
                BackendEdgeArgument { value: *value, ty: binding.ty, span }
            }))
            .collect();
    let conversion =
        values.counted.map(|counted| converted(counted, (values.increment, index), counter, span));
    let count = [
        BackendInstruction::Constant { result: values.one, ty: counter, value: 1, span },
        BackendInstruction::IntegerBinary {
            result: values.next,
            operation: BackendIntegerBinaryOp::Add,
            left: values.counted.unwrap_or(values.increment),
            right: values.one,
            ty: counter,
            span,
        },
        BackendInstruction::Jump { target: blocks.header, arguments, span },
    ];
    let instructions = conversion.into_iter().chain(count).collect();
    BackendBlock { id: blocks.increment, parameters, instructions }
}

/// The value `source` as `result`, a value of the type `target_type`.
fn converted(
    result: BackendValueId,
    (source, source_type): (BackendValueId, BackendValueType),
    target_type: BackendValueType,
    span: SourceSpan,
) -> BackendInstruction {
    BackendInstruction::IntegerCast { result, source, source_type, target_type, span }
}

pub(in crate::codegen::body) fn replace_jump_arguments(
    mut block: BackendBlock,
    target: BackendBlockId,
    edge_arguments: Vec<BackendEdgeArgument>,
) -> BackendBlock {
    if let Some(BackendInstruction::Jump { target: actual, arguments: current, .. }) =
        block.instructions.last_mut()
        && *actual == target
        && current.is_empty()
    {
        *current = edge_arguments;
    }
    block
}

pub(in crate::codegen::body) fn replace_jump_arguments_in_block(
    block: &mut BackendBlock,
    target: BackendBlockId,
    edge_arguments: &[BackendEdgeArgument],
) {
    if let Some(BackendInstruction::Jump { target: actual, arguments, .. }) =
        block.instructions.last_mut()
        && *actual == target
        && arguments.is_empty()
    {
        *arguments = edge_arguments.to_vec();
    }
}
