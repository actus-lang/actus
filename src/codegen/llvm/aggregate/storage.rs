use std::collections::BTreeMap;

use llvm_sys::core::{
    LLVMBuildGEP2, LLVMBuildLoad2, LLVMBuildMemMove, LLVMBuildStore, LLVMBuildTrunc, LLVMBuildZExt,
    LLVMConstInt, LLVMGetIntTypeWidth, LLVMInt8TypeInContext, LLVMInt64TypeInContext,
    LLVMSetAlignment, LLVMTypeOf,
};
use llvm_sys::prelude::{LLVMBuilderRef, LLVMContextRef, LLVMValueRef};

use super::super::super::{BackendEmitError, BackendInstruction, BackendValueId, BackendValueType};

/// The slot `id` of the frame of the verb, for a value of `layout`.
/// REQ-CG-0121
pub(in crate::codegen::llvm) fn frame_slot(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    id: BackendValueId,
    layout: crate::codegen::BackendLayout,
) -> Result<LLVMValueRef, BackendEmitError> {
    let ty = super::super::values::llvm_type(context, BackendValueType::Aggregate { layout })?;
    let name = std::ffi::CString::new(format!("slot{}", id.0)).expect("a number has no NUL byte");
    let address = crate::codegen::llvm::memory::entry_slot(builder, ty, &name)?;
    unsafe { LLVMSetAlignment(address, layout.alignment) };
    Ok(address)
}

pub(in crate::codegen::llvm) fn emit_aggregate_instruction(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    match instruction {
        BackendInstruction::AggregateFieldLoad { .. } => {
            emit_aggregate_field_load(context, builder, instruction, values)
        }
        BackendInstruction::PackedFieldLoad { .. } => {
            super::packed::emit_packed_field_load(context, builder, instruction, values)
        }
        BackendInstruction::PackedFieldStore { .. } => {
            super::packed::emit_packed_field_store(context, builder, instruction, values)
        }
        BackendInstruction::ArrayElementLoad { .. } => {
            super::arrays::emit_array_element_load(context, builder, instruction, values)
        }
        BackendInstruction::ArrayElementStore { .. } => {
            super::arrays::emit_array_element_store(context, builder, instruction, values)
        }
        _ => Err(BackendEmitError("LLVM aggregate instruction expected".to_owned())),
    }
}

pub(in crate::codegen::llvm) fn emit_aggregate_field_load(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::AggregateFieldLoad { result, base, offset, field_layout, ty, .. } =
        instruction
    else {
        return Err(BackendEmitError("LLVM aggregate field load expected".to_owned()));
    };
    let base = values.get(base).copied().ok_or_else(|| {
        BackendEmitError(format!("LLVM aggregate base {} is unavailable", base.0))
    })?;
    let address = field_address(context, builder, base, *offset)?;
    if matches!(ty, BackendValueType::Aggregate { .. } | BackendValueType::Enum { .. }) {
        // Aggregate values are represented by their storage address in the
        // neutral contract. Preserve that address for nested indexed stores so
        // mutations update the owning aggregate instead of a detached copy.
        values.insert(*result, address);
    } else {
        let value_type = super::super::values::llvm_type(context, *ty)?;
        let value = unsafe {
            LLVMBuildLoad2(builder, value_type, address, c"aggregate.field.load".as_ptr().cast())
        };
        if value.is_null() {
            return Err(BackendEmitError("LLVM failed to load aggregate field".to_owned()));
        }
        unsafe {
            LLVMSetAlignment(value, aggregate_field_alignment(*offset, field_layout.alignment))
        };
        values.insert(*result, value);
    }
    Ok(false)
}

pub(in crate::codegen::llvm) fn emit_aggregate_field_store(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::AggregateFieldStore { base, offset, field_layout, value, ty, .. } =
        instruction
    else {
        return Err(BackendEmitError("LLVM aggregate field store expected".to_owned()));
    };
    let base = values.get(base).copied().ok_or_else(|| {
        BackendEmitError(format!("LLVM aggregate base {} is unavailable", base.0))
    })?;
    let value = values.get(value).copied().ok_or_else(|| {
        BackendEmitError(format!("LLVM aggregate field value {} is unavailable", value.0))
    })?;
    let address = field_address(context, builder, base, *offset)?;
    let copy_layout = match ty {
        BackendValueType::Aggregate { layout } => *layout,
        BackendValueType::Enum { layout } => layout.layout,
        _ => {
            let value = coerce_scalar_value(context, builder, value, *ty)?;
            let store = unsafe { LLVMBuildStore(builder, value, address) };
            if store.is_null() {
                return Err(BackendEmitError("LLVM failed to store aggregate field".to_owned()));
            }
            unsafe {
                LLVMSetAlignment(store, aggregate_field_alignment(*offset, field_layout.alignment))
            };
            return Ok(false);
        }
    };
    {
        let size = unsafe {
            LLVMConstInt(LLVMInt64TypeInContext(context), u64::from(copy_layout.size), 0)
        };
        let copy = unsafe {
            LLVMBuildMemMove(
                builder,
                address,
                aggregate_field_alignment(*offset, copy_layout.alignment),
                value,
                copy_layout.alignment,
                size,
            )
        };
        if copy.is_null() {
            return Err(BackendEmitError("LLVM failed to copy aggregate field".to_owned()));
        }
    }
    let _ = ty;
    Ok(false)
}

fn aggregate_field_alignment(offset: u32, natural_alignment: u32) -> u32 {
    if natural_alignment > 1 && !offset.is_multiple_of(natural_alignment) {
        1
    } else {
        natural_alignment
    }
}

fn coerce_scalar_value(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    value: LLVMValueRef,
    ty: BackendValueType,
) -> Result<LLVMValueRef, BackendEmitError> {
    let target = super::super::values::llvm_type(context, ty)?;
    let source_width = unsafe { LLVMGetIntTypeWidth(LLVMTypeOf(value)) };
    let target_width = unsafe { LLVMGetIntTypeWidth(target) };
    if source_width == 0 || target_width == 0 || source_width == target_width {
        return Ok(value);
    }
    let value = if source_width < target_width {
        unsafe { LLVMBuildZExt(builder, value, target, c"aggregate.field.zext".as_ptr().cast()) }
    } else {
        unsafe { LLVMBuildTrunc(builder, value, target, c"aggregate.field.trunc".as_ptr().cast()) }
    };
    (!value.is_null())
        .then_some(value)
        .ok_or_else(|| BackendEmitError("LLVM failed to coerce aggregate field value".to_owned()))
}

pub(super) fn field_address(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    base: LLVMValueRef,
    offset: u32,
) -> Result<LLVMValueRef, BackendEmitError> {
    let index = unsafe { LLVMConstInt(LLVMInt64TypeInContext(context), u64::from(offset), 0) };
    let address = unsafe {
        LLVMBuildGEP2(
            builder,
            LLVMInt8TypeInContext(context),
            base,
            &index as *const _ as *mut _,
            1,
            c"aggregate.field".as_ptr().cast(),
        )
    };
    (!address.is_null())
        .then_some(address)
        .ok_or_else(|| BackendEmitError("LLVM failed to address aggregate field".to_owned()))
}
