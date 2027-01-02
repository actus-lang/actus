//! The actions on bytes that the code of a target without a C library calls: LLVM writes a copy or
//! a fill of many bytes as a call of `memmove`, `memcpy` or `memset`, and nothing else has them
//! there.

use std::collections::BTreeSet;
use std::ffi::CString;

use ::object::{Object, ObjectSymbol};
use llvm_sys::core::{
    LLVMCreateMemoryBufferWithMemoryRangeCopy, LLVMDisposeMemoryBuffer, LLVMGetModuleContext,
};
use llvm_sys::ir_reader::LLVMParseIRInContext2;
use llvm_sys::linker::LLVMLinkModules2;
use llvm_sys::prelude::LLVMModuleRef;
use target_lexicon::BinaryFormat;

use super::super::BackendEmitError;
use crate::target::TargetSpec;

/// An action on bytes, by its symbol.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct ByteAction(&'static str);

const ACTIONS: [ByteAction; 3] =
    [ByteAction("memcpy"), ByteAction("memmove"), ByteAction("memset")];

/// The actions that `object` calls and does not have. The names of the ARM ABI for them belong to
/// its builtins, which call the plain ones in turn.
/// REQ-CG-0126
pub(super) fn called_by(object: &[u8]) -> Result<BTreeSet<ByteAction>, BackendEmitError> {
    let file = ::object::File::parse(object)
        .map_err(|error| BackendEmitError(format!("LLVM object could not be read: {error}")))?;
    let missing = file.symbols().filter(|symbol| symbol.is_undefined());
    let called = missing.filter_map(|symbol| {
        let name = symbol.name().ok()?;
        let name = name.strip_prefix("__aeabi_").unwrap_or(name).trim_end_matches(['4', '8']);
        let name = if name == "memclr" { "memset" } else { name };
        ACTIONS.into_iter().find(|action| action.0 == name)
    });
    Ok(called.collect())
}

/// Defines `action` in `module`. Every object that calls it has it, and one of another origin with
/// the same symbol takes its place.
/// REQ-CG-0126
pub(super) fn define(
    module: LLVMModuleRef,
    action: ByteAction,
    target: &TargetSpec,
) -> Result<(), BackendEmitError> {
    let failed = || BackendEmitError(format!("LLVM failed to define `{}`", action.0));
    let text = CString::new(text_of(action, target)).map_err(|_| failed())?;
    unsafe {
        let buffer = LLVMCreateMemoryBufferWithMemoryRangeCopy(
            text.as_ptr(),
            text.as_bytes().len(),
            c"actus.bytes".as_ptr(),
        );
        let (mut defined, mut message) = (std::ptr::null_mut(), std::ptr::null_mut());
        let context = LLVMGetModuleContext(module);
        let refused = LLVMParseIRInContext2(context, buffer, &raw mut defined, &raw mut message);
        LLVMDisposeMemoryBuffer(buffer);
        if refused != 0 {
            let failed = format!("LLVM failed to define `{}`", action.0);
            return Err(BackendEmitError(super::object::format_llvm_error(message, &failed)));
        }
        (LLVMLinkModules2(module, defined) == 0).then_some(()).ok_or_else(failed)
    }
}

fn text_of(action: ByteAction, target: &TargetSpec) -> String {
    let text = match action.0 {
        "memset" => include_str!("byte_fill.ll"),
        _ => include_str!("byte_copy.ll"),
    };
    let bytes = target.pointer_width.bytes();
    let ones = (u64::MAX / 0xff) >> (64 - 8 * u32::from(bytes));
    // Only one of several equal definitions stays in an image, where the format can say so.
    let (group, member) = match target.object_format {
        BinaryFormat::Elf => (format!("${} = comdat any", action.0), "comdat"),
        _ => (String::new(), ""),
    };
    text.replace("GROUP", &group)
        .replace("MEMBER", member)
        .replace("NAME", action.0)
        .replace("WORD", &format!("i{}", target.pointer_width.bits()))
        .replace("BYTES", &bytes.to_string())
        .replace("REST", &(bytes - 1).to_string())
        .replace("ONES", &ones.to_string())
}
