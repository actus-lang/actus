//! The values of an `Option` whose payload is an address: the address itself, or the null address
//! for `None`, as [`BackendValueType::NichePointerOption`] holds them.

use std::collections::BTreeMap;

use llvm_sys::LLVMIntPredicate;
use llvm_sys::core::{
    LLVMBuildICmp, LLVMBuildSelect, LLVMConstInt, LLVMConstNull, LLVMInt32TypeInContext,
    LLVMPointerTypeInContext,
};
use llvm_sys::prelude::{LLVMBuilderRef, LLVMContextRef, LLVMValueRef};

use super::super::abi::{OPTION_NONE, OPTION_SOME};
use super::super::{BackendEmitError, BackendInstruction, BackendValueId};

pub(super) fn emit(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    let held = |value: &BackendValueId| {
        values.get(value).copied().ok_or_else(|| {
            BackendEmitError(format!("LLVM address option {} is unavailable", value.0))
        })
    };
    let null = unsafe { LLVMConstNull(LLVMPointerTypeInContext(context, 0)) };
    let (result, value) = match instruction {
        BackendInstruction::AddressOptionConstruct { result, payload, .. } => {
            (*result, payload.as_ref().map_or(Ok(null), held)?)
        }
        BackendInstruction::AddressOptionPayload { result, subject, .. } => {
            (*result, held(subject)?)
        }
        BackendInstruction::AddressOptionTag { result, subject, .. } => {
            (*result, emit_tag(context, builder, held(subject)?, null)?)
        }
        _ => return Err(BackendEmitError("LLVM address option instruction expected".to_owned())),
    };
    values.insert(result, value);
    Ok(false)
}

fn emit_tag(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    subject: LLVMValueRef,
    null: LLVMValueRef,
) -> Result<LLVMValueRef, BackendEmitError> {
    let tag =
        |tag: u32| unsafe { LLVMConstInt(LLVMInt32TypeInContext(context), u64::from(tag), 0) };
    let value = unsafe {
        let equal = LLVMIntPredicate::LLVMIntEQ;
        let is_none = LLVMBuildICmp(builder, equal, subject, null, c"option.none".as_ptr());
        LLVMBuildSelect(
            builder,
            is_none,
            tag(OPTION_NONE),
            tag(OPTION_SOME),
            c"option.tag".as_ptr(),
        )
    };
    (!value.is_null())
        .then_some(value)
        .ok_or_else(|| BackendEmitError("LLVM failed to read the tag of an option".to_owned()))
}
