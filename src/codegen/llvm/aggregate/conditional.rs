//! Reads and writes of storage that exists only when a condition holds: the
//! block of a box (ADR-0147).

use std::collections::BTreeMap;

use llvm_sys::core::{
    LLVMAddIncoming, LLVMAppendBasicBlockInContext, LLVMBuildBr, LLVMBuildCondBr, LLVMBuildLoad2,
    LLVMBuildPhi, LLVMConstNull, LLVMGetBasicBlockParent, LLVMGetInsertBlock,
    LLVMPositionBuilderAtEnd,
};
use llvm_sys::prelude::{LLVMBasicBlockRef, LLVMBuilderRef, LLVMContextRef, LLVMValueRef};

use super::super::super::{BackendEmitError, BackendInstruction, BackendValueId};
use super::storage::{field_address, initialize_aggregate_field};

/// The two blocks that a conditional access adds: one for the access, and one
/// where both paths continue.
struct Detour {
    skipped_from: LLVMBasicBlockRef,
    taken: LLVMBasicBlockRef,
    next: LLVMBasicBlockRef,
}

/// Branches on `condition` and leaves the builder in the block of the access.
fn begin(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    condition: LLVMValueRef,
) -> Result<Detour, BackendEmitError> {
    let detour = unsafe {
        let skipped_from = LLVMGetInsertBlock(builder);
        let parent = LLVMGetBasicBlockParent(skipped_from);
        let taken = LLVMAppendBasicBlockInContext(context, parent, c"block.when".as_ptr().cast());
        let next = LLVMAppendBasicBlockInContext(context, parent, c"block.next".as_ptr().cast());
        Detour { skipped_from, taken, next }
    };
    if unsafe { LLVMBuildCondBr(builder, condition, detour.taken, detour.next) }.is_null() {
        return Err(BackendEmitError("LLVM failed to branch around a block access".to_owned()));
    }
    unsafe { LLVMPositionBuilderAtEnd(builder, detour.taken) };
    Ok(detour)
}

/// Joins the path of the access with the one around it.
fn end(builder: LLVMBuilderRef, detour: &Detour) -> Result<(), BackendEmitError> {
    if unsafe { LLVMBuildBr(builder, detour.next) }.is_null() {
        return Err(BackendEmitError("LLVM failed to join after a block access".to_owned()));
    }
    unsafe { LLVMPositionBuilderAtEnd(builder, detour.next) };
    Ok(())
}

fn value_of(
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
    id: BackendValueId,
) -> Result<LLVMValueRef, BackendEmitError> {
    values
        .get(&id)
        .copied()
        .ok_or_else(|| BackendEmitError(format!("LLVM block access value {} is unavailable", id.0)))
}

/// REQ-CG-0046: loads a field of a block that exists only when the condition
/// holds, and gives zero otherwise.
pub(super) fn emit_field_load_when(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::AggregateFieldLoadWhen { result, condition, base, offset, ty, .. } =
        instruction
    else {
        return Err(BackendEmitError("LLVM conditional field load expected".to_owned()));
    };
    let (condition, base) = (value_of(values, *condition)?, value_of(values, *base)?);
    let value_type = super::super::values::llvm_type(context, *ty)?;
    let detour = begin(context, builder, condition)?;
    let address = field_address(context, builder, base, *offset)?;
    let loaded =
        unsafe { LLVMBuildLoad2(builder, value_type, address, c"block.load".as_ptr().cast()) };
    end(builder, &detour)?;
    let phi = unsafe { LLVMBuildPhi(builder, value_type, c"block.value".as_ptr().cast()) };
    if loaded.is_null() || phi.is_null() {
        return Err(BackendEmitError("LLVM failed to load from a block".to_owned()));
    }
    let mut incoming = [loaded, unsafe { LLVMConstNull(value_type) }];
    let mut blocks = [detour.taken, detour.skipped_from];
    unsafe { LLVMAddIncoming(phi, incoming.as_mut_ptr(), blocks.as_mut_ptr(), 2) };
    values.insert(*result, phi);
    Ok(false)
}

/// REQ-STD-0019: writes the parts of a value into the zeroed block of a box
/// when the block exists.
pub(super) fn emit_initialize_when(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::AggregateInitializeWhen { condition, base, fields, .. } = instruction
    else {
        return Err(BackendEmitError("LLVM conditional initialization expected".to_owned()));
    };
    let (condition, base) = (value_of(values, *condition)?, value_of(values, *base)?);
    let detour = begin(context, builder, condition)?;
    for field in fields {
        initialize_aggregate_field(context, builder, base, field, values)?;
    }
    end(builder, &detour)?;
    Ok(false)
}
