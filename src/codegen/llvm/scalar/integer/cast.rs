use std::collections::BTreeMap;

use super::super::super::guards::emit_check_failure;
use llvm_sys::LLVMIntPredicate;
use llvm_sys::core::{
    LLVMAppendBasicBlockInContext, LLVMBuildAnd, LLVMBuildCondBr, LLVMBuildICmp, LLVMBuildSExt,
    LLVMBuildTrunc, LLVMBuildZExt, LLVMConstInt, LLVMPositionBuilderAtEnd,
};
use llvm_sys::prelude::{LLVMBasicBlockRef, LLVMBuilderRef, LLVMValueRef};

use super::super::super::super::{
    BackendEmitError, BackendInstruction, BackendValueId, BackendValueType,
};

pub(in crate::codegen::llvm) fn emit_integer_cast(
    site: &super::overflow::OverflowSite<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    let (context, builder, function) = (site.context, site.builder, site.function);
    let BackendInstruction::IntegerCast { result, source, source_type, target_type, span } =
        instruction
    else {
        return Err(BackendEmitError("LLVM integer cast expected".to_owned()));
    };
    let source_value = values
        .get(source)
        .copied()
        .ok_or_else(|| BackendEmitError(format!("LLVM cast source {} is unavailable", source.0)))?;
    let wide = widen_value(context, builder, source_value, *source_type)?;
    let valid = validity(context, builder, wide, *source_type, *target_type)?;
    let (ok_block, trap_block) = append_blocks(context, function, *span)?;
    if unsafe { LLVMBuildCondBr(builder, valid, ok_block, trap_block) }.is_null() {
        return Err(BackendEmitError("LLVM failed to emit integer cast branch".to_owned()));
    }
    unsafe { LLVMPositionBuilderAtEnd(builder, trap_block) };
    emit_check_failure(context, function, builder, site.failure)?;
    unsafe { LLVMPositionBuilderAtEnd(builder, ok_block) };
    let converted = convert_value(context, builder, wide, *target_type)?;
    values.insert(*result, converted);
    Ok(false)
}

fn widen_value(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    value: LLVMValueRef,
    ty: BackendValueType,
) -> Result<LLVMValueRef, BackendEmitError> {
    let (signed, width) = match ty {
        BackendValueType::Integer { signed, width } => (signed, width),
        BackendValueType::Bool => (false, 1),
        _ => return Err(BackendEmitError("LLVM cast source must be an integer".to_owned())),
    };
    if width == 64 {
        return Ok(value);
    }
    let value = unsafe {
        if signed {
            LLVMBuildSExt(builder, value, i64_type(context), c"actus.cast.sext".as_ptr())
        } else {
            LLVMBuildZExt(builder, value, i64_type(context), c"actus.cast.zext".as_ptr())
        }
    };
    (!value.is_null())
        .then_some(value)
        .ok_or_else(|| BackendEmitError("LLVM failed to widen integer cast source".to_owned()))
}

/// Whether `value`, a number of the type `source` at 64 bits, is a number of the type `target`.
fn validity(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    value: LLVMValueRef,
    source: BackendValueType,
    target: BackendValueType,
) -> Result<LLVMValueRef, BackendEmitError> {
    let limits = source
        .cast_limits(target)
        .ok_or_else(|| BackendEmitError("LLVM cast types are invalid".to_owned()))?;
    let (above, below) = match limits.source_signed {
        true => (LLVMIntPredicate::LLVMIntSGE, LLVMIntPredicate::LLVMIntSLE),
        false => (LLVMIntPredicate::LLVMIntUGE, LLVMIntPredicate::LLVMIntULE),
    };
    let bounds = [(above, limits.smallest.map(i64::cast_unsigned)), (below, limits.largest)];
    let mut valid = unsafe { LLVMConstInt(bool_type(context), 1, 0) };
    for (predicate, bound) in bounds {
        let Some(bound) = bound else { continue };
        valid = unsafe {
            let bound = LLVMConstInt(i64_type(context), bound, 0);
            let holds =
                LLVMBuildICmp(builder, predicate, value, bound, c"actus.cast.bound".as_ptr());
            LLVMBuildAnd(builder, valid, holds, c"actus.cast.valid".as_ptr())
        };
    }
    (!valid.is_null())
        .then_some(valid)
        .ok_or_else(|| BackendEmitError("LLVM failed to emit integer cast bounds".to_owned()))
}

/// The checked number at the width of its type.
fn convert_value(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    value: LLVMValueRef,
    target: BackendValueType,
) -> Result<LLVMValueRef, BackendEmitError> {
    if matches!(target, BackendValueType::Integer { width: 64, .. }) {
        return Ok(value);
    }
    let target = super::super::super::values::llvm_type(context, target)?;
    let converted = unsafe { LLVMBuildTrunc(builder, value, target, c"actus.cast.trunc".as_ptr()) };
    (!converted.is_null())
        .then_some(converted)
        .ok_or_else(|| BackendEmitError("LLVM failed to narrow integer cast result".to_owned()))
}

fn append_blocks(
    context: llvm_sys::prelude::LLVMContextRef,
    function: LLVMValueRef,
    span: crate::lexer::SourceSpan,
) -> Result<(LLVMBasicBlockRef, LLVMBasicBlockRef), BackendEmitError> {
    let suffix = format!("{}.{}", span.start, span.end);
    let ok_name = std::ffi::CString::new(format!("actus.cast.ok.{suffix}"))
        .map_err(|_| BackendEmitError("LLVM cast block name contains NUL".to_owned()))?;
    let trap_name = std::ffi::CString::new(format!("actus.cast.trap.{suffix}"))
        .map_err(|_| BackendEmitError("LLVM cast block name contains NUL".to_owned()))?;
    let ok = unsafe { LLVMAppendBasicBlockInContext(context, function, ok_name.as_ptr()) };
    let trap = unsafe { LLVMAppendBasicBlockInContext(context, function, trap_name.as_ptr()) };
    if ok.is_null() || trap.is_null() {
        return Err(BackendEmitError("LLVM failed to create integer cast blocks".to_owned()));
    }
    Ok((ok, trap))
}

fn i64_type(context: llvm_sys::prelude::LLVMContextRef) -> llvm_sys::prelude::LLVMTypeRef {
    unsafe { llvm_sys::core::LLVMInt64TypeInContext(context) }
}

fn bool_type(context: llvm_sys::prelude::LLVMContextRef) -> llvm_sys::prelude::LLVMTypeRef {
    unsafe { llvm_sys::core::LLVMInt1TypeInContext(context) }
}
