use std::collections::BTreeMap;

use super::super::super::{
    BackendEmitError, BackendInstruction, BackendValueId, BackendValueType, RuntimeCheckReporting,
};
use super::super::enums::{emit_enum_construct, emit_enum_discriminant, emit_enum_payload};
use super::super::guards::{
    emit_trap_if_array_index_out_of_bounds, emit_trap_if_buffer_index_out_of_bounds,
    emit_trap_if_shift_count_out_of_range, emit_trap_if_signed_division_overflow,
    emit_trap_if_zero,
};
use super::super::literals::emit_string_literal;
use super::float::{emit_float_cast, emit_float_compare, emit_float_constant, emit_float_negate};
use super::integer::{
    OverflowSite, emit_integer_binary, emit_integer_cast, emit_integer_compare, emit_integer_unary,
};
use super::loan::emit_scalar_loan;
use llvm_sys::core::LLVMConstInt;
use llvm_sys::prelude::{LLVMBuilderRef, LLVMValueRef};

pub(in crate::codegen::llvm) fn emit_scalar_instruction(
    context: llvm_sys::prelude::LLVMContextRef,
    builder: LLVMBuilderRef,
    function: LLVMValueRef,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
    checks: &RuntimeCheckReporting,
) -> Option<Result<bool, BackendEmitError>> {
    let failure = checks.failure(instruction);
    let site = OverflowSite { context, function, builder, failure: failure.as_deref() };
    let result = match instruction {
        BackendInstruction::Constant { result, ty, value, .. } => {
            emit_constant(context, *result, *ty, *value, values)
        }
        BackendInstruction::FloatConstant { .. } => {
            emit_float_constant(context, instruction, values)
        }
        BackendInstruction::StringLiteral { result, value, .. } => {
            emit_string_literal(builder, *result, value, values)
        }
        BackendInstruction::IntegerBinary { .. } => emit_integer_binary(&site, instruction, values),
        BackendInstruction::IntegerCast { .. } => emit_integer_cast(&site, instruction, values),
        BackendInstruction::FloatCast { .. } => {
            emit_float_cast(context, builder, instruction, values)
        }
        BackendInstruction::TrapIfZero { .. }
        | BackendInstruction::TrapIfSignedDivisionOverflow { .. }
        | BackendInstruction::TrapIfShiftCountOutOfRange { .. }
        | BackendInstruction::TrapIfArrayIndexOutOfBounds { .. }
        | BackendInstruction::TrapIfBufferIndexOutOfBounds { .. } => {
            emit_guard(&site, instruction, values)
        }
        BackendInstruction::IntegerCompare { .. } => {
            emit_integer_compare(builder, instruction, values)
        }
        BackendInstruction::ScalarSelect { .. } => emit_scalar_select(builder, instruction, values),
        BackendInstruction::FloatCompare { .. } => emit_float_compare(builder, instruction, values),
        BackendInstruction::FloatNegate { .. } => emit_float_negate(builder, instruction, values),
        BackendInstruction::IntegerUnary { .. } => emit_integer_unary(&site, instruction, values),
        BackendInstruction::EnumDiscriminant { .. } => {
            emit_enum_discriminant(context, builder, instruction, values)
        }
        BackendInstruction::EnumPayload { .. } | BackendInstruction::EnumPayloadBinding { .. } => {
            emit_enum_payload(context, builder, instruction, values)
        }
        BackendInstruction::EnumConstruct { .. } => {
            emit_enum_construct(context, builder, instruction, values)
        }
        BackendInstruction::ScalarLoanLoad { .. }
        | BackendInstruction::ScalarLoanStore { .. }
        | BackendInstruction::ScalarLoanMaterialize { .. } => {
            emit_scalar_loan(context, builder, instruction, values)
        }
        _ => return None,
    };
    Some(result)
}

fn emit_scalar_select(
    builder: LLVMBuilderRef,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    let BackendInstruction::ScalarSelect { result, condition, then_value, else_value, .. } =
        instruction
    else {
        return Err(BackendEmitError("LLVM scalar select expected".to_owned()));
    };
    let condition = values.get(condition).copied().ok_or_else(|| {
        BackendEmitError(format!("LLVM select condition {} is unavailable", condition.0))
    })?;
    let then_value = values.get(then_value).copied().ok_or_else(|| {
        BackendEmitError(format!("LLVM select then value {} is unavailable", then_value.0))
    })?;
    let else_value = values.get(else_value).copied().ok_or_else(|| {
        BackendEmitError(format!("LLVM select else value {} is unavailable", else_value.0))
    })?;
    let value = unsafe {
        llvm_sys::core::LLVMBuildSelect(
            builder,
            condition,
            then_value,
            else_value,
            c"actus.select".as_ptr(),
        )
    };
    if value.is_null() {
        return Err(BackendEmitError("LLVM failed to emit scalar select".to_owned()));
    }
    values.insert(*result, value);
    Ok(false)
}

fn emit_guard(
    site: &OverflowSite<'_>,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    let (context, builder, function, failure) =
        (site.context, site.builder, site.function, site.failure);
    match instruction {
        BackendInstruction::TrapIfZero { .. } => {
            emit_trap_if_zero(context, builder, function, instruction, values, failure)
        }
        BackendInstruction::TrapIfSignedDivisionOverflow { .. } => {
            emit_trap_if_signed_division_overflow(
                context,
                builder,
                function,
                instruction,
                values,
                failure,
            )
        }
        BackendInstruction::TrapIfShiftCountOutOfRange { .. } => {
            emit_trap_if_shift_count_out_of_range(
                context,
                builder,
                function,
                instruction,
                values,
                failure,
            )
        }
        BackendInstruction::TrapIfArrayIndexOutOfBounds { .. } => {
            emit_trap_if_array_index_out_of_bounds(
                context,
                builder,
                function,
                instruction,
                values,
                failure,
            )
        }
        BackendInstruction::TrapIfBufferIndexOutOfBounds { .. } => {
            emit_trap_if_buffer_index_out_of_bounds(
                context,
                builder,
                function,
                instruction,
                values,
                failure,
            )
        }
        _ => Err(BackendEmitError("LLVM guard instruction is not supported".to_owned())),
    }
}

fn emit_constant(
    context: llvm_sys::prelude::LLVMContextRef,
    result: BackendValueId,
    ty: BackendValueType,
    value: u64,
    values: &mut BTreeMap<BackendValueId, LLVMValueRef>,
) -> Result<bool, BackendEmitError> {
    let llvm_type = super::super::values::llvm_type(context, ty)?;
    let (value, extended) = match ty {
        // A negated literal arrives sign-extended to 64 bits; LLVM needs only the type's own bits.
        BackendValueType::Integer { width, .. } if width < 64 => {
            (value & ((1_u64 << width) - 1), false)
        }
        BackendValueType::Integer { signed, width } => (value, signed && width > 64),
        _ => (value, false),
    };
    let constant = unsafe { LLVMConstInt(llvm_type, value, extended.into()) };
    if constant.is_null() {
        return Err(BackendEmitError("LLVM failed to create integer constant".to_owned()));
    }
    values.insert(result, constant);
    Ok(false)
}
