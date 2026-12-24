use std::collections::BTreeMap;

use llvm_sys::LLVMAttributeFunctionIndex;
use llvm_sys::LLVMIntPredicate;
use llvm_sys::core::{
    LLVMAddAttributeAtIndex, LLVMAddFunction, LLVMAppendBasicBlockInContext, LLVMBuildAnd,
    LLVMBuildCall2, LLVMBuildCondBr, LLVMBuildGlobalString, LLVMBuildICmp, LLVMBuildSExt,
    LLVMBuildShl, LLVMBuildUnreachable, LLVMBuildZExt, LLVMConstAllOnes, LLVMConstInt,
    LLVMConstNull, LLVMCreateEnumAttribute, LLVMFunctionType, LLVMGetEnumAttributeKindForName,
    LLVMGetGlobalParent, LLVMGetIntTypeWidth, LLVMGetIntrinsicDeclaration, LLVMGetNamedFunction,
    LLVMInt64TypeInContext, LLVMLookupIntrinsicID, LLVMPointerTypeInContext,
    LLVMPositionBuilderAtEnd, LLVMTypeOf, LLVMVoidTypeInContext,
};
use llvm_sys::prelude::{LLVMBuilderRef, LLVMValueRef};

use super::super::{BackendEmitError, BackendInstruction, BackendValueId};

pub(super) fn emit_trap_if_zero(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    function: LLVMValueRef,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
    failure: Option<&str>,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::TrapIfZero { value, span, .. } = instruction else {
        return Err(BackendEmitError("LLVM zero guard expected".to_owned()));
    };
    let value = values.get(value).copied().ok_or_else(|| {
        BackendEmitError(format!("LLVM zero-guard value {} is unavailable", value.0))
    })?;
    let zero = unsafe { LLVMConstNull(LLVMTypeOf(value)) };
    let condition = unsafe {
        LLVMBuildICmp(
            builder,
            LLVMIntPredicate::LLVMIntNE,
            value,
            zero,
            c"actus.divisor.nonzero".as_ptr(),
        )
    };
    if condition.is_null() {
        return Err(BackendEmitError("LLVM failed to emit zero guard comparison".to_owned()));
    }
    let suffix = format!("{}.{}", span.start, span.end);
    let ok_name = std::ffi::CString::new(format!("actus.divisor.ok.{suffix}"))
        .map_err(|_| BackendEmitError("LLVM zero-guard block name contains NUL".to_owned()))?;
    let trap_name = std::ffi::CString::new(format!("actus.divisor.trap.{suffix}"))
        .map_err(|_| BackendEmitError("LLVM zero-guard block name contains NUL".to_owned()))?;
    let ok_block = unsafe { LLVMAppendBasicBlockInContext(context, function, ok_name.as_ptr()) };
    let trap_block =
        unsafe { LLVMAppendBasicBlockInContext(context, function, trap_name.as_ptr()) };
    if ok_block.is_null() || trap_block.is_null() {
        return Err(BackendEmitError("LLVM failed to create zero-guard blocks".to_owned()));
    }
    if unsafe { LLVMBuildCondBr(builder, condition, ok_block, trap_block) }.is_null() {
        return Err(BackendEmitError("LLVM failed to emit zero-guard branch".to_owned()));
    }
    unsafe {
        LLVMPositionBuilderAtEnd(builder, trap_block);
        emit_check_failure(context, function, builder, failure)?;
        LLVMPositionBuilderAtEnd(builder, ok_block);
    }
    Ok(false)
}

/// Ends the current block at a failed runtime check: with a call to the
/// runtime's check-failure report when `failure` holds its message
/// (ADR-0117), otherwise with the target's trap instruction.
pub(super) fn emit_check_failure(
    context: llvm_sys::prelude::LLVMContextRef,
    function: LLVMValueRef,
    builder: LLVMBuilderRef,
    failure: Option<&str>,
) -> Result<(), BackendEmitError> {
    let Some(message) = failure else {
        return emit_llvm_trap(context, function, builder);
    };
    let message = std::ffi::CString::new(message)
        .map_err(|_| BackendEmitError("LLVM check-failure message contains NUL".to_owned()))?;
    let symbol = std::ffi::CString::new(crate::runtime::RUNTIME_CHECK_FAILED_SYMBOL)
        .map_err(|_| BackendEmitError("LLVM runtime symbol contains NUL".to_owned()))?;
    unsafe {
        let module = LLVMGetGlobalParent(function);
        let pointer = LLVMPointerTypeInContext(context, 0);
        let mut parameters = [pointer];
        let report_type =
            LLVMFunctionType(LLVMVoidTypeInContext(context), parameters.as_mut_ptr(), 1, 0);
        let mut report = LLVMGetNamedFunction(module, symbol.as_ptr());
        if report.is_null() {
            report = LLVMAddFunction(module, symbol.as_ptr(), report_type);
            let no_return = LLVMGetEnumAttributeKindForName(c"noreturn".as_ptr(), 8);
            let cold = LLVMGetEnumAttributeKindForName(c"cold".as_ptr(), 4);
            for kind in [no_return, cold] {
                let attribute = LLVMCreateEnumAttribute(context, kind, 0);
                LLVMAddAttributeAtIndex(report, LLVMAttributeFunctionIndex, attribute);
            }
        }
        let text =
            LLVMBuildGlobalString(builder, message.as_ptr(), c"actus.check.message".as_ptr());
        let mut arguments = [text];
        if text.is_null()
            || LLVMBuildCall2(builder, report_type, report, arguments.as_mut_ptr(), 1, c"".as_ptr())
                .is_null()
            || LLVMBuildUnreachable(builder).is_null()
        {
            return Err(BackendEmitError("LLVM failed to emit a runtime check report".to_owned()));
        }
    }
    Ok(())
}

pub(super) fn emit_llvm_trap(
    context: llvm_sys::prelude::LLVMContextRef,
    function: LLVMValueRef,
    builder: LLVMBuilderRef,
) -> Result<(), BackendEmitError> {
    unsafe {
        let module = LLVMGetGlobalParent(function);
        if module.is_null() {
            return Err(BackendEmitError("LLVM trap function has no parent module".to_owned()));
        }
        let name = b"llvm.trap";
        let intrinsic_id = LLVMLookupIntrinsicID(name.as_ptr().cast(), name.len());
        if intrinsic_id == 0 {
            return Err(BackendEmitError("LLVM trap intrinsic is unavailable".to_owned()));
        }
        let trap = LLVMGetIntrinsicDeclaration(module, intrinsic_id, std::ptr::null_mut(), 0);
        if trap.is_null() {
            return Err(BackendEmitError("LLVM failed to declare trap intrinsic".to_owned()));
        }
        let trap_type =
            LLVMFunctionType(LLVMVoidTypeInContext(context), std::ptr::null_mut(), 0, 0);
        if LLVMBuildCall2(builder, trap_type, trap, std::ptr::null_mut(), 0, c"".as_ptr()).is_null()
        {
            return Err(BackendEmitError("LLVM failed to emit trap intrinsic call".to_owned()));
        }
        if LLVMBuildUnreachable(builder).is_null() {
            return Err(BackendEmitError("LLVM failed to terminate trap block".to_owned()));
        }
    }
    Ok(())
}

/// `number` in a type that holds it and every limit that a guard compares it with.
/// REQ-CG-0060, REQ-CG-0068
fn number_of_64_bits_or_more(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    number: LLVMValueRef,
    signed: bool,
) -> Result<LLVMValueRef, BackendEmitError> {
    let name = c"actus.guard.number".as_ptr();
    let number = unsafe {
        let wide = LLVMInt64TypeInContext(context);
        match (LLVMGetIntTypeWidth(LLVMTypeOf(number)) < 64, signed) {
            (false, _) => number,
            (true, true) => LLVMBuildSExt(builder, number, wide, name),
            (true, false) => LLVMBuildZExt(builder, number, wide, name),
        }
    };
    (!number.is_null())
        .then_some(number)
        .ok_or_else(|| BackendEmitError("LLVM failed to widen a guarded number".to_owned()))
}

pub(super) fn emit_trap_if_shift_count_out_of_range(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    function: LLVMValueRef,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
    failure: Option<&str>,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::TrapIfShiftCountOutOfRange { count, width, span, .. } = instruction
    else {
        return Err(BackendEmitError("LLVM shift-count guard expected".to_owned()));
    };
    let count = values.get(count).copied().ok_or_else(|| {
        BackendEmitError(format!("LLVM shift-count value {} is unavailable", count.0))
    })?;
    let count = number_of_64_bits_or_more(context, builder, count, false)?;
    let limit = unsafe { LLVMConstInt(LLVMTypeOf(count), u64::from(*width), 0) };
    let condition = unsafe {
        LLVMBuildICmp(
            builder,
            LLVMIntPredicate::LLVMIntULT,
            count,
            limit,
            c"actus.shift.valid".as_ptr(),
        )
    };
    if condition.is_null() {
        return Err(BackendEmitError("LLVM failed to emit shift-count guard".to_owned()));
    }
    let suffix = format!("{}.{}", span.start, span.end);
    let ok_name = std::ffi::CString::new(format!("actus.shift.ok.{suffix}"))
        .map_err(|_| BackendEmitError("LLVM shift guard block name contains NUL".to_owned()))?;
    let trap_name = std::ffi::CString::new(format!("actus.shift.trap.{suffix}"))
        .map_err(|_| BackendEmitError("LLVM shift guard block name contains NUL".to_owned()))?;
    let ok_block = unsafe { LLVMAppendBasicBlockInContext(context, function, ok_name.as_ptr()) };
    let trap_block =
        unsafe { LLVMAppendBasicBlockInContext(context, function, trap_name.as_ptr()) };
    if ok_block.is_null() || trap_block.is_null() {
        return Err(BackendEmitError("LLVM failed to create shift guard blocks".to_owned()));
    }
    if unsafe { LLVMBuildCondBr(builder, condition, ok_block, trap_block) }.is_null() {
        return Err(BackendEmitError("LLVM failed to emit shift guard branch".to_owned()));
    }
    unsafe {
        LLVMPositionBuilderAtEnd(builder, trap_block);
        emit_check_failure(context, function, builder, failure)?;
        LLVMPositionBuilderAtEnd(builder, ok_block);
    }
    Ok(false)
}

pub(super) fn emit_trap_if_array_index_out_of_bounds(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    function: LLVMValueRef,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
    failure: Option<&str>,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::TrapIfArrayIndexOutOfBounds { index, signed, capacity, span, .. } =
        instruction
    else {
        return Err(BackendEmitError("LLVM array-index guard expected".to_owned()));
    };
    let index = guard_value(values, *index, "array-index value")?;
    let index = number_of_64_bits_or_more(context, builder, index, *signed)?;
    let limit = unsafe { LLVMConstInt(LLVMTypeOf(index), u64::from(*capacity), 0) };
    let condition = unsafe {
        LLVMBuildICmp(
            builder,
            LLVMIntPredicate::LLVMIntULT,
            index,
            limit,
            c"actus.array.index.valid".as_ptr(),
        )
    };
    if condition.is_null() {
        return Err(BackendEmitError("LLVM failed to emit array-index guard".to_owned()));
    }
    let (ok_block, trap_block) = append_guard_blocks(context, function, "array.index", *span)?;
    if unsafe { LLVMBuildCondBr(builder, condition, ok_block, trap_block) }.is_null() {
        return Err(BackendEmitError("LLVM failed to emit array-index guard branch".to_owned()));
    }
    unsafe {
        LLVMPositionBuilderAtEnd(builder, trap_block);
        emit_check_failure(context, function, builder, failure)?;
        LLVMPositionBuilderAtEnd(builder, ok_block);
    }
    Ok(false)
}

pub(super) fn emit_trap_if_buffer_index_out_of_bounds(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    function: LLVMValueRef,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
    failure: Option<&str>,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::TrapIfBufferIndexOutOfBounds { status, span, .. } = instruction else {
        return Err(BackendEmitError("LLVM Buffer-index guard expected".to_owned()));
    };
    let status = guard_value(values, *status, "Buffer-index status")?;
    let zero = unsafe { LLVMConstInt(LLVMTypeOf(status), 0, 0) };
    let condition = unsafe {
        LLVMBuildICmp(
            builder,
            LLVMIntPredicate::LLVMIntSGE,
            status,
            zero,
            c"actus.buffer.index.valid".as_ptr(),
        )
    };
    if condition.is_null() {
        return Err(BackendEmitError("LLVM failed to emit Buffer-index guard".to_owned()));
    }
    let (ok_block, trap_block) = append_guard_blocks(context, function, "buffer.index", *span)?;
    if unsafe { LLVMBuildCondBr(builder, condition, ok_block, trap_block) }.is_null() {
        return Err(BackendEmitError("LLVM failed to emit Buffer-index guard branch".to_owned()));
    }
    unsafe {
        LLVMPositionBuilderAtEnd(builder, trap_block);
        emit_check_failure(context, function, builder, failure)?;
        LLVMPositionBuilderAtEnd(builder, ok_block);
    }
    Ok(false)
}

pub(super) fn emit_trap_if_signed_division_overflow(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    function: LLVMValueRef,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
    failure: Option<&str>,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::TrapIfSignedDivisionOverflow { left, right, width, span, .. } =
        instruction
    else {
        return Err(BackendEmitError("LLVM signed-division guard expected".to_owned()));
    };
    let left = guard_value(values, *left, "division left operand")?;
    let right = guard_value(values, *right, "division right operand")?;
    let overflow = build_division_overflow_condition(builder, left, right, *width)?;
    let (ok_block, trap_block) = append_guard_blocks(context, function, "division", *span)?;
    if unsafe { LLVMBuildCondBr(builder, overflow, trap_block, ok_block) }.is_null() {
        return Err(BackendEmitError("LLVM failed to emit division guard branch".to_owned()));
    }
    unsafe {
        LLVMPositionBuilderAtEnd(builder, trap_block);
        emit_check_failure(context, function, builder, failure)?;
        LLVMPositionBuilderAtEnd(builder, ok_block);
    }
    Ok(false)
}

/// `left == MIN && right == -1` at `width` bits.
fn build_division_overflow_condition(
    builder: LLVMBuilderRef,
    left: LLVMValueRef,
    right: LLVMValueRef,
    width: u8,
) -> Result<LLVMValueRef, BackendEmitError> {
    let ty = unsafe { LLVMTypeOf(left) };
    // `LLVMConstInt` keeps bits above the type's width when the value does
    // not fit (`u64::MAX` in an `i32`), and LLVM then folds the comparison
    // against such a constant to `false`, deleting the guard. Build both
    // constants from values that fit the width.
    let minimum = unsafe {
        LLVMBuildShl(
            builder,
            LLVMConstInt(ty, 1, 0),
            LLVMConstInt(ty, u64::from(width) - 1, 0),
            c"actus.div.minimum".as_ptr(),
        )
    };
    let minus_one = unsafe { LLVMConstAllOnes(ty) };
    let minimum_match = unsafe {
        LLVMBuildICmp(
            builder,
            LLVMIntPredicate::LLVMIntEQ,
            left,
            minimum,
            c"actus.div.min".as_ptr(),
        )
    };
    let minus_one_match = unsafe {
        LLVMBuildICmp(
            builder,
            LLVMIntPredicate::LLVMIntEQ,
            right,
            minus_one,
            c"actus.div.negone".as_ptr(),
        )
    };
    let overflow = unsafe {
        LLVMBuildAnd(builder, minimum_match, minus_one_match, c"actus.div.overflow".as_ptr())
    };
    if minimum_match.is_null() || minus_one_match.is_null() || overflow.is_null() {
        return Err(BackendEmitError("LLVM failed to emit signed-division guard".to_owned()));
    }
    Ok(overflow)
}

fn append_guard_blocks(
    context: llvm_sys::prelude::LLVMContextRef,
    function: LLVMValueRef,
    kind: &str,
    span: crate::lexer::SourceSpan,
) -> Result<
    (llvm_sys::prelude::LLVMBasicBlockRef, llvm_sys::prelude::LLVMBasicBlockRef),
    BackendEmitError,
> {
    let suffix = format!("{}.{}", span.start, span.end);
    let ok_name = std::ffi::CString::new(format!("actus.{kind}.ok.{suffix}"))
        .map_err(|_| BackendEmitError("LLVM guard block name contains NUL".to_owned()))?;
    let trap_name = std::ffi::CString::new(format!("actus.{kind}.trap.{suffix}"))
        .map_err(|_| BackendEmitError("LLVM guard block name contains NUL".to_owned()))?;
    let ok_block = unsafe { LLVMAppendBasicBlockInContext(context, function, ok_name.as_ptr()) };
    let trap_block =
        unsafe { LLVMAppendBasicBlockInContext(context, function, trap_name.as_ptr()) };
    if ok_block.is_null() || trap_block.is_null() {
        return Err(BackendEmitError("LLVM failed to create guard blocks".to_owned()));
    }
    Ok((ok_block, trap_block))
}

fn guard_value(
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
    id: BackendValueId,
    role: &str,
) -> Result<LLVMValueRef, BackendEmitError> {
    values
        .get(&id)
        .copied()
        .ok_or_else(|| BackendEmitError(format!("LLVM {role} {} is unavailable", id.0)))
}
