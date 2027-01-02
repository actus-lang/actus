use std::collections::BTreeMap;
use std::ffi::CString;

use llvm_sys::core::LLVMBuildCall2;
use llvm_sys::prelude::{LLVMBuilderRef, LLVMValueRef};

use super::super::{BackendEmitError, BackendValueId};
use super::declarations::FunctionDeclaration;

/// Calls `callee`. A callee that returns an aggregate or an enum, an Actus
/// verb or a C function alike, writes it into a slot of this frame passed as
/// the hidden first argument, and the result is the address of that slot.
///
/// REQ-CG-0032, REQ-FFI-0001, REQ-CG-0122
pub(super) fn emit_call(
    builder: LLVMBuilderRef,
    callee: &str,
    argument_ids: &[BackendValueId],
    result: Option<BackendValueId>,
    declarations: &BTreeMap<String, FunctionDeclaration>,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<(), BackendEmitError> {
    let declaration = declarations
        .get(callee)
        .copied()
        .ok_or_else(|| BackendEmitError(format!("LLVM callee `{callee}` is unavailable")))?;
    let mut arguments = collect_arguments(callee, argument_ids, values)?;
    if declaration.return_slot && result.is_none() {
        // The caller hands the slot over.
        validate_argument_count(callee, argument_ids, declaration.parameter_count + 1)?;
        return build_call(builder, declaration, None, &mut arguments).map(|_| ());
    }
    validate_argument_count(callee, argument_ids, declaration.parameter_count)?;
    let return_slot = prepare_return_slot(builder, declaration, result, &mut arguments)?;
    let call = build_call(builder, declaration, result, &mut arguments)?;
    record_call_result(declaration, result, return_slot, call, values)
}

/// REQ-CG-0012: calls `function` with the ABI of the declaration of `callee`,
/// whose receiver is `data`, followed by the lowered `argument_ids`. The caller that hands the slot
/// of the result over names it before them.
/// REQ-CG-0122
pub(super) fn emit_indirect_call(
    builder: LLVMBuilderRef,
    (callee, function, data): (&str, LLVMValueRef, LLVMValueRef),
    argument_ids: &[BackendValueId],
    result: Option<BackendValueId>,
    declarations: &BTreeMap<String, FunctionDeclaration>,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<(), BackendEmitError> {
    let declaration = declarations
        .get(callee)
        .copied()
        .ok_or_else(|| BackendEmitError(format!("LLVM callee `{callee}` is unavailable")))?;
    let indirect = FunctionDeclaration { value: function, ..declaration };
    let mut arguments = collect_arguments(callee, argument_ids, values)?;
    if declaration.return_slot && result.is_none() {
        validate_argument_count(callee, argument_ids, declaration.parameter_count)?;
        arguments.insert(1, data);
        return build_call(builder, indirect, None, &mut arguments).map(|_| ());
    }
    validate_argument_count(callee, argument_ids, declaration.parameter_count.saturating_sub(1))?;
    arguments.insert(0, data);
    let return_slot = prepare_return_slot(builder, declaration, result, &mut arguments)?;
    let call = build_call(builder, indirect, result, &mut arguments)?;
    record_call_result(declaration, result, return_slot, call, values)
}

fn validate_argument_count(
    callee: &str,
    arguments: &[BackendValueId],
    expected: usize,
) -> Result<(), BackendEmitError> {
    if arguments.len() == expected {
        return Ok(());
    }
    Err(BackendEmitError(format!(
        "LLVM call `{callee}` expects {expected} arguments, got {}",
        arguments.len()
    )))
}

fn collect_arguments(
    callee: &str,
    ids: &[BackendValueId],
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<Vec<LLVMValueRef>, BackendEmitError> {
    ids.iter()
        .map(|id| {
            values.get(id).copied().ok_or_else(|| {
                BackendEmitError(format!("LLVM call `{callee}` value {} is unavailable", id.0))
            })
        })
        .collect()
}

fn prepare_return_slot(
    builder: LLVMBuilderRef,
    declaration: FunctionDeclaration,
    result: Option<BackendValueId>,
    arguments: &mut Vec<LLVMValueRef>,
) -> Result<Option<LLVMValueRef>, BackendEmitError> {
    if !declaration.return_slot {
        return Ok(None);
    }
    let result = result.ok_or_else(|| {
        BackendEmitError("LLVM return-slot call requires a result value".to_owned())
    })?;
    let slot_name = CString::new(format!("slot{}", result.0))
        .map_err(|_| BackendEmitError("LLVM return slot name contains NUL".to_owned()))?;
    let slot =
        crate::codegen::llvm::memory::entry_slot(builder, declaration.return_type, &slot_name)?;
    arguments.insert(0, slot);
    Ok(Some(slot))
}

fn build_call(
    builder: LLVMBuilderRef,
    declaration: FunctionDeclaration,
    result: Option<BackendValueId>,
    arguments: &mut [LLVMValueRef],
) -> Result<LLVMValueRef, BackendEmitError> {
    let call_name = if declaration.returns_void {
        CString::new("")
    } else {
        CString::new(result.map(|id| format!("call{}", id.0)).unwrap_or_default())
    }
    .map_err(|_| BackendEmitError("LLVM call name contains NUL".to_owned()))?;
    let call = unsafe {
        LLVMBuildCall2(
            builder,
            declaration.function_type,
            declaration.value,
            arguments.as_mut_ptr(),
            arguments.len() as u32,
            call_name.as_ptr(),
        )
    };
    (!call.is_null())
        .then_some(call)
        .ok_or_else(|| BackendEmitError("LLVM failed to build call".to_owned()))
}

fn record_call_result(
    declaration: FunctionDeclaration,
    result: Option<BackendValueId>,
    return_slot: Option<LLVMValueRef>,
    call: LLVMValueRef,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<(), BackendEmitError> {
    let Some(result) = result else { return Ok(()) };
    if let Some(slot) = return_slot {
        values.insert(result, slot);
    } else if declaration.returns_void {
        return Err(BackendEmitError("LLVM call result cannot be void".to_owned()));
    } else {
        values.insert(result, call);
    }
    Ok(())
}
