//! LLVM realisation of the dynamic role instructions (ADR-0017, REQ-CG-0012):
//! the vtable data object, the two-word record of an `abs dynamic` object, and
//! the indirect call through a vtable slot.

use std::collections::BTreeMap;
use std::ffi::CString;

use llvm_sys::LLVMLinkage;
use llvm_sys::core::{
    LLVMAddGlobal, LLVMArrayType2, LLVMBuildGEP2, LLVMBuildLoad2, LLVMBuildStore, LLVMConstArray2,
    LLVMConstInt, LLVMGetGlobalParent, LLVMGetNamedGlobal, LLVMInt64TypeInContext,
    LLVMPointerTypeInContext, LLVMSetGlobalConstant, LLVMSetInitializer, LLVMSetLinkage,
};
use llvm_sys::prelude::{LLVMBuilderRef, LLVMContextRef, LLVMValueRef};

use super::super::{BackendEmitError, BackendValueId, SymbolIdentity};
use super::declarations::FunctionDeclaration;

/// REQ-CG-0012: the address of the word `index` of the table at `base`.
fn word_address(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    base: LLVMValueRef,
    index: u32,
) -> Result<LLVMValueRef, BackendEmitError> {
    let word = unsafe { LLVMPointerTypeInContext(context, 0) };
    let mut offset =
        [unsafe { LLVMConstInt(LLVMInt64TypeInContext(context), u64::from(index), 0) }];
    let address =
        unsafe { LLVMBuildGEP2(builder, word, base, offset.as_mut_ptr(), 1, c"word".as_ptr()) };
    (!address.is_null())
        .then_some(address)
        .ok_or_else(|| BackendEmitError("LLVM failed to address a dynamic object word".to_owned()))
}

fn load_word(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    base: LLVMValueRef,
    index: u32,
) -> Result<LLVMValueRef, BackendEmitError> {
    let address = word_address(context, builder, base, index)?;
    let word = unsafe {
        LLVMBuildLoad2(
            builder,
            LLVMPointerTypeInContext(context, 0),
            address,
            c"dynamic.word".as_ptr(),
        )
    };
    (!word.is_null())
        .then_some(word)
        .ok_or_else(|| BackendEmitError("LLVM failed to load a dynamic object word".to_owned()))
}

fn store_word(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    base: LLVMValueRef,
    index: u32,
    value: LLVMValueRef,
) -> Result<(), BackendEmitError> {
    let address = word_address(context, builder, base, index)?;
    (!unsafe { LLVMBuildStore(builder, value, address) }.is_null())
        .then_some(())
        .ok_or_else(|| BackendEmitError("LLVM failed to store a dynamic object word".to_owned()))
}

/// REQ-CG-0012: the vtable data object `vtable`, defined once per module with
/// the addresses of `slots` in order.
fn vtable_global(
    context: LLVMContextRef,
    function: LLVMValueRef,
    vtable: &SymbolIdentity,
    slots: &[SymbolIdentity],
    declarations: &BTreeMap<String, FunctionDeclaration>,
) -> Result<LLVMValueRef, BackendEmitError> {
    let module = unsafe { LLVMGetGlobalParent(function) };
    let name = CString::new(vtable.as_str())
        .map_err(|_| BackendEmitError("LLVM vtable symbol contains NUL".to_owned()))?;
    let existing = unsafe { LLVMGetNamedGlobal(module, name.as_ptr()) };
    if !existing.is_null() {
        return Ok(existing);
    }
    let mut entries = slots
        .iter()
        .map(|slot| {
            declarations.get(slot.as_str()).map(|declaration| declaration.value).ok_or_else(|| {
                BackendEmitError(format!("LLVM vtable method `{}` is unavailable", slot.as_str()))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let word = unsafe { LLVMPointerTypeInContext(context, 0) };
    let table = unsafe { LLVMArrayType2(word, entries.len() as u64) };
    let global = unsafe { LLVMAddGlobal(module, table, name.as_ptr()) };
    if global.is_null() {
        return Err(BackendEmitError("LLVM rejected a vtable data object".to_owned()));
    }
    unsafe {
        LLVMSetInitializer(
            global,
            LLVMConstArray2(word, entries.as_mut_ptr(), entries.len() as u64),
        );
        LLVMSetGlobalConstant(global, 1);
        LLVMSetLinkage(global, LLVMLinkage::LLVMInternalLinkage);
    }
    Ok(global)
}

/// What a dynamic instruction is emitted with.
pub(super) struct DynamicEmission<'a> {
    pub(super) context: LLVMContextRef,
    pub(super) builder: LLVMBuilderRef,
    pub(super) function: LLVMValueRef,
    pub(super) declarations: &'a BTreeMap<String, FunctionDeclaration>,
}

/// REQ-CG-0012, REQ-CG-0013: stores the data address and the vtable address in a stack
/// record of two words and binds `result` to the record.
pub(super) fn emit_object_construct(
    emission: &DynamicEmission<'_>,
    (result, data): (BackendValueId, BackendValueId),
    (vtable, slots): (&SymbolIdentity, &[SymbolIdentity]),
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<(), BackendEmitError> {
    let data_value = values.get(&data).copied().ok_or_else(|| {
        BackendEmitError(format!("LLVM dynamic object data value {} is unavailable", data.0))
    })?;
    let table =
        vtable_global(emission.context, emission.function, vtable, slots, emission.declarations)?;
    let word = unsafe { LLVMPointerTypeInContext(emission.context, 0) };
    let record_type = unsafe { LLVMArrayType2(word, 2) };
    let record = super::memory::entry_slot(emission.builder, record_type, c"dynamic.record")?;
    store_word(emission.context, emission.builder, record, 0, data_value)?;
    store_word(emission.context, emission.builder, record, 1, table)?;
    values.insert(result, record);
    Ok(())
}

/// REQ-CG-0012: loads the function in `slot` of the vtable of the record at
/// `receiver` and the data address, and returns them with the declaration
/// whose function type types the indirect call.
pub(super) fn load_target(
    emission: &DynamicEmission<'_>,
    receiver: LLVMValueRef,
    slot: u32,
) -> Result<(LLVMValueRef, LLVMValueRef), BackendEmitError> {
    let data = load_word(emission.context, emission.builder, receiver, 0)?;
    let table = load_word(emission.context, emission.builder, receiver, 1)?;
    let function = load_word(emission.context, emission.builder, table, slot)?;
    Ok((data, function))
}
