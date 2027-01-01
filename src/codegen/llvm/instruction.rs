use std::collections::BTreeMap;

use super::super::{BackendEmitError, BackendFunction, BackendInstruction, BackendValueId};
use super::branches::{emit_branch, emit_jump};
use super::calls::{emit_call, emit_indirect_call};
use super::cleanup::emit_cleanup;
use super::control_flow::BlockParameters;
use super::declarations::FunctionDeclaration;
use super::failures::emit_failure;
use super::memory::emit_memory_copy;
use super::returns::emit_return;
use llvm_sys::prelude::{LLVMBuilderRef, LLVMValueRef};

pub(super) struct InstructionContext<'a> {
    pub(super) context: llvm_sys::prelude::LLVMContextRef,
    pub(super) builder: LLVMBuilderRef,
    pub(super) pointer_width: u8,
    pub(super) function: &'a BackendFunction,
    pub(super) declaration: FunctionDeclaration,
    pub(super) declarations: &'a BTreeMap<String, FunctionDeclaration>,
    pub(super) runtime_checks: &'a super::super::RuntimeCheckReporting,
    pub(super) blocks:
        &'a BTreeMap<super::super::BackendBlockId, llvm_sys::prelude::LLVMBasicBlockRef>,
    pub(super) block_parameters: &'a BlockParameters,
    pub(super) values: &'a mut BTreeMap<BackendValueId, LLVMValueRef>,
}

pub(super) fn emit_instruction(
    context: &mut InstructionContext<'_>,
    instruction: &BackendInstruction,
) -> Result<bool, BackendEmitError> {
    if let Some(result) = super::scalar::emit_scalar_instruction(
        context.context,
        context.builder,
        context.declaration.value,
        instruction,
        context.values,
        context.runtime_checks,
    ) {
        return result;
    }
    emit_non_scalar_instruction(context, instruction)
}

fn emit_non_scalar_instruction(
    context: &mut InstructionContext<'_>,
    instruction: &BackendInstruction,
) -> Result<bool, BackendEmitError> {
    if let Some(result) = emit_control_transfer(
        context.builder,
        instruction,
        context.blocks,
        context.block_parameters,
        context.values,
    )
    .map_err(|error| {
        BackendEmitError(format!("LLVM function `{}`: {error}", context.function.symbol.as_str()))
    })? {
        return Ok(result);
    }
    emit_non_control_instruction(context, instruction)
}

fn emit_non_control_instruction(
    context: &mut InstructionContext<'_>,
    instruction: &BackendInstruction,
) -> Result<bool, BackendEmitError> {
    if let BackendInstruction::ArenaConstruct { .. } | BackendInstruction::ArenaPlace { .. } =
        instruction
    {
        let failure = context.runtime_checks.failure(instruction);
        return super::arena::emit(
            context.context,
            context.builder,
            context.pointer_width,
            instruction,
            context.values,
            failure.as_deref(),
        );
    }
    if let BackendInstruction::DynamicObjectConstruct { .. }
    | BackendInstruction::DynamicCall { .. } = instruction
    {
        return emit_dynamic_instruction(context, instruction);
    }
    if is_aggregate_instruction(instruction) {
        return super::aggregate::emit_aggregate_instruction(
            context.context,
            context.builder,
            instruction,
            context.declarations,
            context.values,
        );
    }
    match instruction {
        BackendInstruction::Return { .. }
        | BackendInstruction::Call { .. }
        | BackendInstruction::Trap { .. }
        | BackendInstruction::Fail { .. } => emit_terminal_instruction(context, instruction),
        BackendInstruction::Cleanup { .. }
        | BackendInstruction::CleanupWhen { .. }
        | BackendInstruction::EachElement { .. }
        | BackendInstruction::MemoryCopy { .. }
        | BackendInstruction::AggregateFieldStore { .. } => {
            emit_runtime_instruction(context, instruction)
        }
        BackendInstruction::FrameSlot { .. }
        | BackendInstruction::ReturnSlotAddress { .. }
        | BackendInstruction::StorageZero { .. } => emit_storage_instruction(context, instruction),
        _ => unreachable!("scalar instruction was not dispatched"),
    }
}

/// The places that the function writes its values to.
/// REQ-CG-0121, REQ-CG-0122, REQ-CG-0123
fn emit_storage_instruction(
    context: &mut InstructionContext<'_>,
    instruction: &BackendInstruction,
) -> Result<bool, BackendEmitError> {
    match instruction {
        BackendInstruction::FrameSlot { result, layout, .. } => {
            let slot = super::aggregate::frame_slot(context.context, context.builder, *layout)?;
            context.values.insert(*result, slot);
        }
        BackendInstruction::ReturnSlotAddress { result, .. } => {
            if !context.declaration.return_slot {
                return Err(BackendEmitError("LLVM function has no return slot".to_owned()));
            }
            let slot = unsafe { llvm_sys::core::LLVMGetParam(context.declaration.value, 0) };
            context.values.insert(*result, slot);
        }
        BackendInstruction::StorageZero { address, size, alignment, .. } => {
            let zeroed = (*address, *size, *alignment);
            super::memory::emit_storage_zero(
                context.context,
                context.builder,
                zeroed,
                context.values,
            )?;
        }
        _ => return Err(BackendEmitError("LLVM storage instruction expected".to_owned())),
    }
    Ok(false)
}

/// REQ-CG-0012: the record of a dynamic object, and a call through its vtable.
fn emit_dynamic_instruction(
    context: &mut InstructionContext<'_>,
    instruction: &BackendInstruction,
) -> Result<bool, BackendEmitError> {
    let emission = super::dynamic::DynamicEmission {
        context: context.context,
        builder: context.builder,
        function: context.declaration.value,
        declarations: context.declarations,
    };
    match instruction {
        BackendInstruction::DynamicObjectConstruct { result, data, vtable, slots, .. } => {
            super::dynamic::emit_object_construct(
                &emission,
                (*result, *data),
                (vtable, slots),
                context.values,
            )?;
        }
        BackendInstruction::DynamicCall { callee, receiver, slot, arguments, result, .. } => {
            let record = context.values.get(receiver).copied().ok_or_else(|| {
                BackendEmitError(format!("LLVM dynamic receiver {} is unavailable", receiver.0))
            })?;
            let (data, function) = super::dynamic::load_target(&emission, record, *slot)?;
            emit_indirect_call(
                context.builder,
                (callee.as_str(), function, data),
                arguments,
                *result,
                context.declarations,
                context.values,
            )?;
        }
        _ => return Err(BackendEmitError("LLVM dynamic instruction expected".to_owned())),
    }
    Ok(false)
}

fn emit_terminal_instruction(
    context: &mut InstructionContext<'_>,
    instruction: &BackendInstruction,
) -> Result<bool, BackendEmitError> {
    match instruction {
        BackendInstruction::Return { value: Some(value), .. }
            if let Some(release) = context.function.return_value.returned_block_release(*value) =>
        {
            super::returns::emit_owned_heap_return(context, *value, release)?;
            Ok(true)
        }
        BackendInstruction::Return { value, .. } => {
            emit_return(
                context.context,
                context.builder,
                context.function,
                context.declaration,
                *value,
                context.values,
            )?;
            Ok(true)
        }
        BackendInstruction::Call { callee, arguments, result, .. } => {
            emit_call(
                context.builder,
                callee.as_str(),
                arguments,
                *result,
                context.declarations,
                context.values,
            )?;
            Ok(false)
        }
        BackendInstruction::Trap { .. } => {
            super::guards::emit_check_failure(
                context.context,
                context.declaration.value,
                context.builder,
                context.runtime_checks.failure(instruction).as_deref(),
            )?;
            Ok(true)
        }
        BackendInstruction::Fail { failure, .. } => {
            emit_failure(
                context.context,
                context.builder,
                context.function,
                context.declaration,
                failure,
                context.values,
            )?;
            Ok(true)
        }
        _ => Err(BackendEmitError("LLVM terminal instruction expected".to_owned())),
    }
}

fn emit_runtime_instruction(
    context: &mut InstructionContext<'_>,
    instruction: &BackendInstruction,
) -> Result<bool, BackendEmitError> {
    match instruction {
        BackendInstruction::Cleanup { action, operand, .. } => emit_cleanup(
            context.context,
            context.builder,
            context.pointer_width,
            action,
            operand.clone(),
            context.declarations,
            context.values,
        ),
        BackendInstruction::CleanupWhen { condition, action, operand, .. } => {
            super::cleanup::emit_conditional_cleanup(
                context.context,
                context.builder,
                context.pointer_width,
                (*condition, action, operand.clone()),
                context.declarations,
                context.values,
            )
        }
        BackendInstruction::EachElement { .. } => super::each_element::emit(context, instruction),
        BackendInstruction::MemoryCopy { .. } => emit_memory_copy_instruction(
            context.context,
            context.builder,
            instruction,
            context.values,
        ),
        BackendInstruction::AggregateFieldStore { .. } => {
            super::aggregate::emit_aggregate_field_store(
                context.context,
                context.builder,
                instruction,
                context.values,
            )
        }
        _ => Err(BackendEmitError("LLVM runtime instruction expected".to_owned())),
    }
}

fn is_aggregate_instruction(instruction: &BackendInstruction) -> bool {
    matches!(
        instruction,
        BackendInstruction::AggregateConstruct { .. }
            | BackendInstruction::AggregateCopy { .. }
            | BackendInstruction::AggregateFieldLoad { .. }
            | BackendInstruction::AggregateFieldLoadWhen { .. }
            | BackendInstruction::AggregateInitializeWhen { .. }
            | BackendInstruction::PackedFieldLoad { .. }
            | BackendInstruction::PackedFieldStore { .. }
            | BackendInstruction::ArenaConstruct { .. }
            | BackendInstruction::ArenaPlace { .. }
            | BackendInstruction::ArrayElementLoad { .. }
            | BackendInstruction::ArrayElementStore { .. }
    )
}

fn emit_control_transfer(
    builder: LLVMBuilderRef,
    instruction: &BackendInstruction,
    blocks: &BTreeMap<super::super::BackendBlockId, llvm_sys::prelude::LLVMBasicBlockRef>,
    block_parameters: &BlockParameters,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<Option<bool>, BackendEmitError> {
    match instruction {
        BackendInstruction::Branch { .. } => {
            emit_branch(builder, instruction, blocks, block_parameters, values)?;
            Ok(Some(true))
        }
        BackendInstruction::Jump { .. } => {
            emit_jump(builder, instruction, blocks, block_parameters, values)?;
            Ok(Some(true))
        }
        _ => Ok(None),
    }
}

fn emit_memory_copy_instruction(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::MemoryCopy { destination, source, size, alignment, .. } = instruction
    else {
        return Err(BackendEmitError("LLVM memory-copy instruction expected".to_owned()));
    };
    emit_memory_copy(context, builder, *destination, *source, *size, *alignment, values)
}
