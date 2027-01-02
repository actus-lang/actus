use std::collections::BTreeMap;
use std::ffi::CString;

use llvm_sys::core::LLVMBuildCall2;
use llvm_sys::prelude::{LLVMBuilderRef, LLVMValueRef};

use super::super::{BackendEmitError, BackendValueId};
use super::declarations::FunctionDeclaration;

/// Calls `callee`. A callee that returns an aggregate or an enum, an Actus verb or a C function
/// alike, writes it into the slot whose address is the first of `argument_ids`, and the call makes
/// no value.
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
    let declaration = declared(callee, declarations)?;
    let mut arguments = collect_arguments(callee, argument_ids, values)?;
    build_call(builder, callee, declaration, result, &mut arguments, values)
}

/// REQ-CG-0012: calls `function` with the ABI of the declaration of `callee`, whose receiver is
/// `data`, followed by the lowered `argument_ids`. The slot of the result stands before them.
/// REQ-CG-0122
pub(super) fn emit_indirect_call(
    builder: LLVMBuilderRef,
    (callee, function, data): (&str, LLVMValueRef, LLVMValueRef),
    argument_ids: &[BackendValueId],
    result: Option<BackendValueId>,
    declarations: &BTreeMap<String, FunctionDeclaration>,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<(), BackendEmitError> {
    let declaration = declared(callee, declarations)?;
    let mut arguments = collect_arguments(callee, argument_ids, values)?;
    let receiver = usize::from(declaration.return_slot).min(arguments.len());
    arguments.insert(receiver, data);
    let indirect = FunctionDeclaration { value: function, ..declaration };
    build_call(builder, callee, indirect, result, &mut arguments, values)
}

fn declared(
    callee: &str,
    declarations: &BTreeMap<String, FunctionDeclaration>,
) -> Result<FunctionDeclaration, BackendEmitError> {
    declarations
        .get(callee)
        .copied()
        .ok_or_else(|| BackendEmitError(format!("LLVM callee `{callee}` is unavailable")))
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

fn build_call(
    builder: LLVMBuilderRef,
    callee: &str,
    declaration: FunctionDeclaration,
    result: Option<BackendValueId>,
    arguments: &mut [LLVMValueRef],
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<(), BackendEmitError> {
    let expected = declaration.parameter_count + usize::from(declaration.return_slot);
    if arguments.len() != expected {
        return Err(BackendEmitError(format!(
            "LLVM call `{callee}` expects {expected} arguments, got {}",
            arguments.len()
        )));
    }
    if declaration.returns_void && result.is_some() {
        return Err(BackendEmitError(format!("LLVM call `{callee}` makes no value")));
    }
    let name = result.filter(|_| !declaration.returns_void);
    let name = CString::new(name.map(|id| format!("call{}", id.0)).unwrap_or_default())
        .map_err(|_| BackendEmitError("LLVM call name contains NUL".to_owned()))?;
    let call = unsafe {
        LLVMBuildCall2(
            builder,
            declaration.function_type,
            declaration.value,
            arguments.as_mut_ptr(),
            arguments.len() as u32,
            name.as_ptr(),
        )
    };
    if call.is_null() {
        return Err(BackendEmitError("LLVM failed to build call".to_owned()));
    }
    values.extend(result.map(|result| (result, call)));
    Ok(())
}
