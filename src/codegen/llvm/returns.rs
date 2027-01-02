use std::collections::BTreeMap;

use llvm_sys::LLVMTypeKind;
use llvm_sys::core::{
    LLVMBuildLoad2, LLVMBuildRet, LLVMBuildRetVoid, LLVMConstInt, LLVMGetTypeKind,
    LLVMInt32TypeInContext, LLVMTypeOf,
};
use llvm_sys::prelude::{LLVMBuilderRef, LLVMContextRef, LLVMValueRef};

use super::super::{
    BackendEmitError, BackendFunction, BackendReturnMode, BackendValueId, BackendValueType,
};
use super::declarations::FunctionDeclaration;

/// Returns from `function`. One with a return slot has written its result there.
/// REQ-CG-0122
pub(super) fn emit_return(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    function: &BackendFunction,
    declaration: FunctionDeclaration,
    value_id: Option<BackendValueId>,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<(), BackendEmitError> {
    match value_id {
        None if declaration.return_slot => {
            unsafe { LLVMBuildRetVoid(builder) };
            Ok(())
        }
        None if function.hosted_entry_return => {
            unsafe {
                LLVMBuildRet(builder, LLVMConstInt(LLVMInt32TypeInContext(context), 0, 0));
            }
            Ok(())
        }
        None if matches!(function.return_value.ty, BackendValueType::Unit) => {
            unsafe { LLVMBuildRetVoid(builder) };
            Ok(())
        }
        None => Err(BackendEmitError("non-unit LLVM function requires a return value".to_owned())),
        Some(value_id) => emit_present_return(builder, function, declaration, value_id, values),
    }
}

fn emit_present_return(
    builder: LLVMBuilderRef,
    function: &BackendFunction,
    declaration: FunctionDeclaration,
    value_id: BackendValueId,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<(), BackendEmitError> {
    let value = values.get(&value_id).copied().ok_or_else(|| {
        BackendEmitError(format!("LLVM return value {} is unavailable", value_id.0))
    })?;
    let value = direct_return_value(builder, function, declaration, value)?;
    unsafe { LLVMBuildRet(builder, value) };
    Ok(())
}

fn direct_return_value(
    builder: LLVMBuilderRef,
    function: &BackendFunction,
    declaration: FunctionDeclaration,
    value: LLVMValueRef,
) -> Result<LLVMValueRef, BackendEmitError> {
    let requires_aggregate_value = matches!(
        function.return_value.passing,
        BackendReturnMode::Direct | BackendReturnMode::DirectAggregate { .. }
    ) && matches!(
        function.return_value.ty,
        BackendValueType::Aggregate { .. } | BackendValueType::Enum { .. }
    );
    if !requires_aggregate_value {
        return Ok(value);
    }
    let value_type = unsafe { LLVMTypeOf(value) };
    if unsafe { LLVMGetTypeKind(value_type) } != LLVMTypeKind::LLVMPointerTypeKind {
        return Ok(value);
    }
    let loaded = unsafe {
        LLVMBuildLoad2(builder, declaration.return_type, value, c"direct.aggregate.return".as_ptr())
    };
    if loaded.is_null() {
        return Err(BackendEmitError(
            "LLVM failed to materialize direct aggregate return".to_owned(),
        ));
    }
    Ok(loaded)
}
