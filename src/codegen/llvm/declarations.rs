use std::ffi::CString;

use llvm_sys::LLVMAttributeFunctionIndex;
use llvm_sys::core::{
    LLVMAddAttributeAtIndex, LLVMAddFunction, LLVMCreateEnumAttribute, LLVMCreateStringAttribute,
    LLVMFunctionType, LLVMGetEnumAttributeKindForName, LLVMGetParam, LLVMPointerTypeInContext,
    LLVMSetParamAlignment, LLVMVoidTypeInContext,
};
use llvm_sys::prelude::{LLVMContextRef, LLVMModuleRef, LLVMTypeRef, LLVMValueRef};

use super::super::{
    BackendEmitError, BackendParameter, BackendPassingMode, BackendReturn, BackendReturnMode,
    BackendValueType,
};
use super::values::llvm_type;

#[derive(Clone, Copy)]
pub(super) struct FunctionDeclaration {
    pub(super) value: LLVMValueRef,
    pub(super) function_type: LLVMTypeRef,
    pub(super) return_type: LLVMTypeRef,
    pub(super) parameter_count: usize,
    pub(super) return_slot: bool,
    pub(super) returns_void: bool,
}

struct ReturnAbi {
    slot_type: LLVMTypeRef,
    return_type: LLVMTypeRef,
    return_slot: bool,
    returns_void: bool,
}

pub(super) fn declare_function(
    context: LLVMContextRef,
    module: LLVMModuleRef,
    symbol: &str,
    parameters: &[BackendParameter],
    return_value: &BackendReturn,
    hosted_entry_return: bool,
) -> Result<FunctionDeclaration, BackendEmitError> {
    let abi = return_abi(context, return_value, hosted_entry_return)?;
    let mut parameter_types = parameters
        .iter()
        .map(|parameter| parameter_type(context, parameter))
        .collect::<Result<Vec<_>, _>>()?;
    if abi.return_slot {
        parameter_types.insert(0, unsafe { LLVMPointerTypeInContext(context, 0) });
    }
    let function_type = unsafe {
        LLVMFunctionType(
            abi.return_type,
            parameter_types.as_mut_ptr(),
            parameter_types.len() as u32,
            0,
        )
    };
    let function_name = CString::new(symbol)
        .map_err(|_| BackendEmitError("LLVM function symbol contains NUL".to_owned()))?;
    let value = unsafe { LLVMAddFunction(module, function_name.as_ptr(), function_type) };
    if value.is_null() {
        return Err(BackendEmitError(format!("LLVM rejected function `{symbol}`")));
    }
    apply_parameter_alignments(value, parameters, return_value, abi.return_slot);
    Ok(FunctionDeclaration {
        value,
        function_type,
        return_type: abi.slot_type,
        parameter_count: parameters.len(),
        return_slot: abi.return_slot,
        returns_void: abi.returns_void,
    })
}

/// The code of a target without a C library raises nothing, and no pass of LLVM may bring a call
/// of a function of the C library into it.
/// REQ-CG-0126
pub(super) fn apply_freestanding_attributes(
    context: LLVMContextRef,
    function: LLVMValueRef,
) -> Result<(), BackendEmitError> {
    let kind = unsafe { LLVMGetEnumAttributeKindForName(c"nounwind".as_ptr(), "nounwind".len()) };
    if kind == 0 {
        return Err(BackendEmitError("LLVM does not expose the nounwind attribute".to_owned()));
    }
    let attribute = unsafe { LLVMCreateEnumAttribute(context, kind, 0) };
    if attribute.is_null() {
        return Err(BackendEmitError("LLVM failed to create the nounwind attribute".to_owned()));
    }
    let name = c"no-builtins";
    let no_library = unsafe {
        LLVMCreateStringAttribute(
            context,
            name.as_ptr(),
            name.count_bytes() as u32,
            c"".as_ptr(),
            0,
        )
    };
    for attribute in [attribute, no_library] {
        unsafe { LLVMAddAttributeAtIndex(function, LLVMAttributeFunctionIndex, attribute) };
    }
    Ok(())
}

/// The return ABI of a function, an Actus verb or a C function alike: a view
/// return takes a header slot (REQ-CG-0021), and an aggregate or enum return
/// takes a slot of the caller and returns `void` (REQ-FFI-0001).
///
/// REQ-CG-0021, REQ-CG-0032, REQ-FFI-0001
fn return_abi(
    context: LLVMContextRef,
    return_value: &BackendReturn,
    hosted_entry_return: bool,
) -> Result<ReturnAbi, BackendEmitError> {
    let return_slot = matches!(return_value.passing, BackendReturnMode::ReturnSlot { .. });
    let value_type = llvm_type(context, return_value.ty)?;
    // The slot of a view return holds the view's header, not the pointer to it.
    let view_layout = match (return_value.ty, &return_value.passing) {
        (BackendValueType::Pointer, BackendReturnMode::ReturnSlot { layout }) => Some(*layout),
        _ => None,
    };
    let slot_type = view_layout
        .map(|layout| llvm_type(context, BackendValueType::Aggregate { layout }))
        .transpose()?
        .unwrap_or(value_type);
    let return_type = if hosted_entry_return {
        unsafe { llvm_sys::core::LLVMInt32TypeInContext(context) }
    } else if return_value.passing == BackendReturnMode::View {
        unsafe { LLVMPointerTypeInContext(context, 0) }
    } else if return_slot {
        unsafe { LLVMVoidTypeInContext(context) }
    } else {
        value_type
    };
    Ok(ReturnAbi {
        slot_type,
        return_type,
        return_slot,
        returns_void: matches!(return_value.ty, BackendValueType::Unit) || return_slot,
    })
}

fn parameter_type(
    context: LLVMContextRef,
    parameter: &BackendParameter,
) -> Result<LLVMTypeRef, BackendEmitError> {
    match &parameter.passing {
        BackendPassingMode::Direct | BackendPassingMode::DirectAggregate { .. } => {
            llvm_type(context, parameter.ty)
        }
        BackendPassingMode::Indirect { .. }
        | BackendPassingMode::Borrowed { .. }
        | BackendPassingMode::ExclusiveLoan { .. }
        | BackendPassingMode::OwnershipTransfer { .. } => {
            Ok(unsafe { LLVMPointerTypeInContext(context, 0) })
        }
        BackendPassingMode::ExclusiveScalarLoan { .. } => {
            Ok(unsafe { LLVMPointerTypeInContext(context, 0) })
        }
    }
}

fn apply_parameter_alignments(
    function: LLVMValueRef,
    parameters: &[BackendParameter],
    return_value: &BackendReturn,
    return_slot: bool,
) {
    if let BackendReturnMode::ReturnSlot { layout } = &return_value.passing {
        let value = unsafe { LLVMGetParam(function, 0) };
        unsafe { LLVMSetParamAlignment(value, layout.alignment) };
    }
    for (index, parameter) in parameters.iter().enumerate() {
        let layout = match &parameter.passing {
            BackendPassingMode::Indirect { layout }
            | BackendPassingMode::Borrowed { layout }
            | BackendPassingMode::ExclusiveLoan { layout }
            | BackendPassingMode::OwnershipTransfer { layout } => Some(*layout),
            BackendPassingMode::ExclusiveScalarLoan { .. } => None,
            BackendPassingMode::Direct | BackendPassingMode::DirectAggregate { .. } => None,
        };
        let Some(layout) = layout else {
            continue;
        };
        let physical_index = index + usize::from(return_slot);
        let value = unsafe { LLVMGetParam(function, physical_index as u32) };
        unsafe { LLVMSetParamAlignment(value, layout.alignment) };
    }
}
