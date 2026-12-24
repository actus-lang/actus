//! What is done for each element of an array, a loop from the last element to
//! the first, so the code does not grow with the array.
//! REQ-CLEAN-0033, REQ-CG-0076

use std::ptr;

use llvm_sys::LLVMIntPredicate;
use llvm_sys::core::{
    LLVMAddIncoming, LLVMAppendBasicBlockInContext, LLVMBuildAdd, LLVMBuildBr, LLVMBuildCondBr,
    LLVMBuildGEP2, LLVMBuildICmp, LLVMBuildMul, LLVMBuildPhi, LLVMBuildSub, LLVMBuildTrunc,
    LLVMConstInt, LLVMGetBasicBlockParent, LLVMGetInsertBlock, LLVMInt8TypeInContext,
    LLVMInt32TypeInContext, LLVMInt64TypeInContext, LLVMPositionBuilderAtEnd,
};
use llvm_sys::prelude::{LLVMBasicBlockRef, LLVMValueRef};

use super::super::{BackendEmitError, BackendInstruction, BackendValueId};
use super::instruction::{InstructionContext, emit_instruction};

pub(super) fn emit(
    context: &mut InstructionContext<'_>,
    instruction: &BackendInstruction,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::EachElement { condition, steps, count, .. } = instruction else {
        return Err(BackendEmitError("LLVM repetition for elements expected".to_owned()));
    };
    let (builder, number) = (context.builder, unsafe { LLVMInt64TypeInContext(context.context) });
    let [each, next] = [c"element.each", c"element.next"].map(|name| unsafe {
        let parent = LLVMGetBasicBlockParent(LLVMGetInsertBlock(builder));
        LLVMAppendBasicBlockInContext(context.context, parent, name.as_ptr())
    });
    let start = unsafe { LLVMGetInsertBlock(builder) };
    match condition {
        Some(condition) => {
            let condition = value_of(context, *condition)?;
            built(unsafe { LLVMBuildCondBr(builder, condition, each, next) })?;
        }
        None => {
            built(unsafe { LLVMBuildBr(builder, each) })?;
        }
    }
    unsafe { LLVMPositionBuilderAtEnd(builder, each) };
    let left = built(unsafe { LLVMBuildPhi(builder, number, c"element.left".as_ptr()) })?;
    let one = unsafe { LLVMConstInt(number, 1, 0) };
    let index = built(unsafe { LLVMBuildSub(builder, left, one, c"element.index".as_ptr()) })?;
    let address = element_address(context, instruction, index)?;
    if let BackendInstruction::EachElement { element, index: number, .. } = instruction {
        let word = unsafe { LLVMInt32TypeInContext(context.context) };
        let index =
            built(unsafe { LLVMBuildTrunc(builder, index, word, c"element.index".as_ptr()) })?;
        context.values.insert(*element, address);
        context.values.insert(*number, index);
    }
    for step in steps {
        emit_instruction(context, step)?;
    }
    let end = unsafe { LLVMGetInsertBlock(builder) };
    let last = unsafe { LLVMConstInt(number, 0, 0) };
    let more = built(unsafe {
        LLVMBuildICmp(builder, LLVMIntPredicate::LLVMIntNE, index, last, c"element.more".as_ptr())
    })?;
    built(unsafe { LLVMBuildCondBr(builder, more, each, next) })?;
    let count = unsafe { LLVMConstInt(number, u64::from(*count), 0) };
    let mut values: [LLVMValueRef; 2] = [count, index];
    let mut blocks: [LLVMBasicBlockRef; 2] = [start, end];
    unsafe { LLVMAddIncoming(left, values.as_mut_ptr(), blocks.as_mut_ptr(), 2) };
    unsafe { LLVMPositionBuilderAtEnd(builder, next) };
    Ok(false)
}

/// The address of the element `index` of the array that `instruction` goes through.
fn element_address(
    context: &InstructionContext<'_>,
    instruction: &BackendInstruction,
    index: LLVMValueRef,
) -> Result<LLVMValueRef, BackendEmitError> {
    let BackendInstruction::EachElement { base, offset, element_layout, .. } = instruction else {
        return Err(BackendEmitError("LLVM repetition for elements expected".to_owned()));
    };
    let base = value_of(context, *base)?;
    let number = unsafe { LLVMInt64TypeInContext(context.context) };
    let constant = |value: u32| unsafe { LLVMConstInt(number, u64::from(value), 0) };
    let (builder, name) = (context.builder, c"element.offset".as_ptr());
    let distance =
        built(unsafe { LLVMBuildMul(builder, index, constant(element_layout.size), name) })?;
    let mut distance = built(unsafe { LLVMBuildAdd(builder, distance, constant(*offset), name) })?;
    let byte = unsafe { LLVMInt8TypeInContext(context.context) };
    let distance: *mut LLVMValueRef = ptr::from_mut(&mut distance);
    built(unsafe { LLVMBuildGEP2(builder, byte, base, distance, 1, c"element.element".as_ptr()) })
}

fn value_of(
    context: &InstructionContext<'_>,
    id: BackendValueId,
) -> Result<LLVMValueRef, BackendEmitError> {
    let missing = || BackendEmitError(format!("LLVM value {} is unavailable", id.0));
    context.values.get(&id).copied().ok_or_else(missing)
}

fn built(value: LLVMValueRef) -> Result<LLVMValueRef, BackendEmitError> {
    let failed =
        || BackendEmitError("LLVM failed to go through the elements of an array".to_owned());
    (!value.is_null()).then_some(value).ok_or_else(failed)
}
