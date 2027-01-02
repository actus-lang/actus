use std::collections::BTreeMap;

use llvm_sys::LLVMTypeKind::LLVMPointerTypeKind;
use llvm_sys::core::{
    LLVMBuildAlloca, LLVMBuildGEP2, LLVMBuildMemMove, LLVMBuildMemSet, LLVMBuildStore,
    LLVMConstInt, LLVMCreateBuilderInContext, LLVMDisposeBuilder, LLVMGetBasicBlockParent,
    LLVMGetEntryBasicBlock, LLVMGetFirstInstruction, LLVMGetInsertBlock, LLVMGetTypeContext,
    LLVMGetTypeKind, LLVMInt8TypeInContext, LLVMInt64TypeInContext, LLVMIntTypeInContext,
    LLVMPositionBuilderAtEnd, LLVMPositionBuilderBefore, LLVMSetAlignment, LLVMTypeOf,
};
use llvm_sys::prelude::{LLVMBuilderRef, LLVMTypeRef, LLVMValueRef};

use super::super::{BackendEmitError, BackendValueId};

/// A stack slot for one value of `ty`, allocated in the entry block of the
/// function `builder` is emitting (ADR-0114). Every slot is static: a loop
/// reuses its slot instead of growing the stack on each iteration, and
/// `mem2reg` and SROA can promote it. This is the only place the LLVM
/// backend calls `LLVMBuildAlloca`.
pub(super) fn entry_slot(
    builder: LLVMBuilderRef,
    ty: LLVMTypeRef,
    name: &std::ffi::CStr,
) -> Result<LLVMValueRef, BackendEmitError> {
    let block = unsafe { LLVMGetInsertBlock(builder) };
    if block.is_null() {
        return Err(BackendEmitError("LLVM stack slot requested outside a block".to_owned()));
    }
    let entry = unsafe { LLVMGetEntryBasicBlock(LLVMGetBasicBlockParent(block)) };
    let entry_builder = unsafe { LLVMCreateBuilderInContext(LLVMGetTypeContext(ty)) };
    let first = unsafe { LLVMGetFirstInstruction(entry) };
    unsafe {
        if first.is_null() {
            LLVMPositionBuilderAtEnd(entry_builder, entry);
        } else {
            LLVMPositionBuilderBefore(entry_builder, first);
        }
    }
    let slot = unsafe { LLVMBuildAlloca(entry_builder, ty, name.as_ptr()) };
    unsafe { LLVMDisposeBuilder(entry_builder) };
    (!slot.is_null())
        .then_some(slot)
        .ok_or_else(|| BackendEmitError("LLVM failed to allocate a stack slot".to_owned()))
}

pub(super) fn emit_memory_copy(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    destination_id: BackendValueId,
    source_id: BackendValueId,
    size: u32,
    alignment: u32,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    let destination = pointer_value(destination_id, values, "destination")?;
    let source = pointer_value(source_id, values, "source")?;
    let length = unsafe { LLVMConstInt(LLVMInt64TypeInContext(context), u64::from(size), 0) };
    let copy =
        unsafe { LLVMBuildMemMove(builder, destination, alignment, source, alignment, length) };
    (!copy.is_null())
        .then_some(false)
        .ok_or_else(|| BackendEmitError("LLVM failed to build memory copy".to_owned()))
}

/// The largest place that is zeroed by single stores. Code generation without optimization turns
/// every `memset`, however small, into a call of the C library, which a freestanding target does
/// not have. An optimizing build joins the stores again.
const ZEROED_BY_STORES: u32 = 4096;

/// Writes zero to `size` bytes at `address`.
/// REQ-CG-0123
pub(super) fn emit_storage_zero(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    (address, size, alignment): (BackendValueId, u32, u32),
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<(), BackendEmitError> {
    let address = pointer_value(address, values, "zeroed")?;
    if size <= ZEROED_BY_STORES {
        return store_zeroes(context, builder, (address, size, alignment));
    }
    let zeroed = unsafe {
        let zero = LLVMConstInt(LLVMInt8TypeInContext(context), 0, 0);
        let size = LLVMConstInt(LLVMInt64TypeInContext(context), u64::from(size), 0);
        LLVMBuildMemSet(builder, address, zero, size, alignment)
    };
    (!zeroed.is_null())
        .then_some(())
        .ok_or_else(|| BackendEmitError("LLVM failed to zero storage".to_owned()))
}

/// Writes zero to `size` bytes at `address`, eight bytes at a time and the rest in smaller steps.
fn store_zeroes(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    (address, size, alignment): (LLVMValueRef, u32, u32),
) -> Result<(), BackendEmitError> {
    let failed = || BackendEmitError("LLVM failed to zero storage".to_owned());
    let mut offset = 0;
    while offset < size {
        let step = [8, 4, 2, 1].into_iter().find(|step| offset + step <= size).unwrap_or(1);
        // The bytes at an offset are aligned as the place is, up to the lowest bit of the offset.
        let aligned =
            if offset == 0 { alignment } else { alignment.min(1 << offset.trailing_zeros()) };
        unsafe {
            let byte = LLVMInt8TypeInContext(context);
            let mut index = LLVMConstInt(LLVMInt64TypeInContext(context), u64::from(offset), 0);
            let place =
                LLVMBuildGEP2(builder, byte, address, &raw mut index, 1, c"zeroed".as_ptr());
            if place.is_null() {
                return Err(failed());
            }
            let zero = LLVMConstInt(LLVMIntTypeInContext(context, step * 8), 0, 0);
            let store = LLVMBuildStore(builder, zero, place);
            if store.is_null() {
                return Err(failed());
            }
            LLVMSetAlignment(store, aligned);
        }
        offset += step;
    }
    Ok(())
}

fn pointer_value(
    id: BackendValueId,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
    role: &str,
) -> Result<LLVMValueRef, BackendEmitError> {
    let value = values.get(&id).copied().ok_or_else(|| {
        BackendEmitError(format!("LLVM memory-copy {role} value {} is unavailable", id.0))
    })?;
    let kind = unsafe { LLVMGetTypeKind(LLVMTypeOf(value)) };
    (kind == LLVMPointerTypeKind)
        .then_some(value)
        .ok_or_else(|| BackendEmitError(format!("LLVM memory-copy {role} must be a pointer")))
}
