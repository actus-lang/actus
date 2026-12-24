use std::collections::BTreeMap;

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{InstBuilder, TrapCode, types};
use cranelift_frontend::FunctionBuilder;
use cranelift_object::ObjectModule;

use super::super::checks::{check_failed_if, emit_check_failure};
use super::narrow::{canonicalize_for, integer_carrier_type};
use super::overflow::{overflowing_in, saturating_in};
use super::wide::{integer_constant, quotient_and_remainder};

use crate::codegen::contract::CastLimits;
use crate::codegen::{
    BackendEmitError, BackendInstruction, BackendIntegerBinaryOp, BackendIntegerCompareOp,
    BackendIntegerUnaryOp, BackendValueId, BackendValueType,
};

pub(in crate::codegen::cranelift) fn lower_integer_binary(
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
    module: &mut ObjectModule,
    failure: Option<&str>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::IntegerBinary { result, operation, left, right, ty, .. } = instruction
    else {
        return Err(BackendEmitError("Cranelift integer operation expected".to_owned()));
    };
    let left = values.get(left).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift binary left operand {} is unavailable", left.0))
    })?;
    let right = values.get(right).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift binary right operand {} is unavailable", right.0))
    })?;
    let right = coerce_integer_width(builder, right, builder.func.dfg.value_type(left));
    let value = match arithmetic(builder, *operation, *ty, (left, right), (module, failure))? {
        Some(value) => value,
        None => match operation {
            BackendIntegerBinaryOp::ShiftLeft => {
                let shifted = builder.ins().ishl(left, right);
                canonicalize_for(builder, shifted, *ty)
            }
            BackendIntegerBinaryOp::ShiftRight if is_signed(*ty) => builder.ins().sshr(left, right),
            BackendIntegerBinaryOp::ShiftRight => builder.ins().ushr(left, right),
            BackendIntegerBinaryOp::BitwiseAnd | BackendIntegerBinaryOp::LogicalAnd => {
                builder.ins().band(left, right)
            }
            BackendIntegerBinaryOp::BitwiseOr | BackendIntegerBinaryOp::LogicalOr => {
                builder.ins().bor(left, right)
            }
            _ => builder.ins().bxor(left, right),
        },
    };
    let value = if matches!(ty, BackendValueType::Bool) {
        let value_type = builder.func.dfg.value_type(value);
        let zero = integer_constant(builder, value_type, 0);
        builder.ins().icmp(IntCC::NotEqual, value, zero)
    } else {
        value
    };
    values.insert(*result, value);
    Ok(())
}

/// The value of an arithmetic operation, or `None` for a shift, bitwise or
/// logical operation.
fn arithmetic(
    builder: &mut FunctionBuilder<'_>,
    operation: BackendIntegerBinaryOp,
    ty: BackendValueType,
    (left, right): (cranelift_codegen::ir::Value, cranelift_codegen::ir::Value),
    (module, failure): (&mut ObjectModule, Option<&str>),
) -> Result<Option<cranelift_codegen::ir::Value>, BackendEmitError> {
    let signed = is_signed(ty);
    Ok(Some(match operation {
        BackendIntegerBinaryOp::Add => {
            let sum = builder.ins().iadd(left, right);
            canonicalize_for(builder, sum, ty)
        }
        BackendIntegerBinaryOp::Subtract => {
            let difference = builder.ins().isub(left, right);
            canonicalize_for(builder, difference, ty)
        }
        BackendIntegerBinaryOp::Multiply => {
            let product = builder.ins().imul(left, right);
            canonicalize_for(builder, product, ty)
        }
        BackendIntegerBinaryOp::TrappingAdd
        | BackendIntegerBinaryOp::TrappingSubtract
        | BackendIntegerBinaryOp::TrappingMultiply => {
            let (value, overflow) = overflowing_in(builder, operation, ty, left, right);
            check_failed_if(module, builder, overflow, TrapCode::INTEGER_OVERFLOW, failure)?;
            value
        }
        BackendIntegerBinaryOp::SaturatingAdd
        | BackendIntegerBinaryOp::SaturatingSubtract
        | BackendIntegerBinaryOp::SaturatingMultiply => {
            saturating_in(builder, operation, ty, left, right)
        }
        BackendIntegerBinaryOp::Divide if builder.func.dfg.value_type(left) == types::I128 => {
            quotient_and_remainder(builder, signed, left, right).0
        }
        BackendIntegerBinaryOp::Remainder if builder.func.dfg.value_type(left) == types::I128 => {
            quotient_and_remainder(builder, signed, left, right).1
        }
        BackendIntegerBinaryOp::Divide if signed => builder.ins().sdiv(left, right),
        BackendIntegerBinaryOp::Divide => builder.ins().udiv(left, right),
        BackendIntegerBinaryOp::Remainder if signed => builder.ins().srem(left, right),
        BackendIntegerBinaryOp::Remainder => builder.ins().urem(left, right),
        _ => return Ok(None),
    }))
}

pub(in crate::codegen::cranelift) fn lower_integer_cast(
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
    module: &mut ObjectModule,
    failure: Option<&str>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::IntegerCast { result, source, source_type, target_type, .. } =
        instruction
    else {
        return Err(BackendEmitError("Cranelift integer cast expected".to_owned()));
    };
    let source_value = values.get(source).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift cast source {} is unavailable", source.0))
    })?;
    let limits = source_type
        .cast_limits(*target_type)
        .ok_or_else(|| BackendEmitError("integer cast types are invalid".to_owned()))?;
    let wide = widen_integer(builder, source_value, (limits.source_signed, limits.width))?;
    let valid = cast_validity(builder, wide, limits);
    let ok_block = builder.create_block();
    let trap_block = builder.create_block();
    builder.ins().brif(valid, ok_block, &[], trap_block, &[]);
    builder.switch_to_block(trap_block);
    emit_check_failure(module, builder, TrapCode::INTEGER_OVERFLOW, failure)?;
    builder.seal_block(trap_block);
    builder.switch_to_block(ok_block);
    builder.seal_block(ok_block);
    let target_ir = integer_ir_type(*target_type)?;
    let converted = if target_ir == builder.func.dfg.value_type(wide) {
        wide
    } else {
        builder.ins().ireduce(target_ir, wide)
    };
    values.insert(*result, converted);
    Ok(())
}

/// `value` at `width` bits, when it does not have as many already.
fn widen_integer(
    builder: &mut FunctionBuilder<'_>,
    value: cranelift_codegen::ir::Value,
    (signed, width): (bool, u8),
) -> Result<cranelift_codegen::ir::Value, BackendEmitError> {
    let wide = integer_ir_type(BackendValueType::Integer { signed, width })?;
    Ok(if builder.func.dfg.value_type(value).bits() >= wide.bits() {
        value
    } else if signed {
        builder.ins().sextend(wide, value)
    } else {
        builder.ins().uextend(wide, value)
    })
}

/// Whether `value`, the source of a cast at the width of `limits`, is within them.
fn cast_validity(
    builder: &mut FunctionBuilder<'_>,
    value: cranelift_codegen::ir::Value,
    limits: CastLimits,
) -> cranelift_codegen::ir::Value {
    let (above, below) = match limits.source_signed {
        true => (IntCC::SignedGreaterThanOrEqual, IntCC::SignedLessThanOrEqual),
        false => (IntCC::UnsignedGreaterThanOrEqual, IntCC::UnsignedLessThanOrEqual),
    };
    let bounds = [(above, limits.smallest), (below, limits.largest.map(u128::cast_signed))];
    let mut valid = builder.ins().iconst(types::I8, 1);
    for (condition, bound) in bounds {
        if let Some(bound) = bound {
            let bound = integer_constant(builder, builder.func.dfg.value_type(value), bound);
            let holds = builder.ins().icmp(condition, value, bound);
            valid = builder.ins().band(valid, holds);
        }
    }
    valid
}

fn integer_ir_type(ty: BackendValueType) -> Result<types::Type, BackendEmitError> {
    match ty {
        BackendValueType::Integer { width, .. } => integer_carrier_type(width),
        _ => None,
    }
    .ok_or_else(|| BackendEmitError("integer cast target must be an integer".to_owned()))
}

pub(in crate::codegen::cranelift) fn lower_trap_if_zero(
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
    module: &mut ObjectModule,
    failure: Option<&str>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::TrapIfZero { value, .. } = instruction else {
        return Err(BackendEmitError("Cranelift zero guard expected".to_owned()));
    };
    let value = values.get(value).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift zero-guard value {} is unavailable", value.0))
    })?;
    let value_type = builder.func.dfg.value_type(value);
    let zero = integer_constant(builder, value_type, 0);
    let nonzero = builder.ins().icmp(IntCC::NotEqual, value, zero);
    let ok_block = builder.create_block();
    let trap_block = builder.create_block();
    builder.ins().brif(nonzero, ok_block, &[], trap_block, &[]);
    builder.switch_to_block(trap_block);
    emit_check_failure(module, builder, TrapCode::INTEGER_DIVISION_BY_ZERO, failure)?;
    builder.seal_block(trap_block);
    builder.switch_to_block(ok_block);
    builder.seal_block(ok_block);
    Ok(())
}

pub(in crate::codegen::cranelift) fn lower_trap_if_shift_count_out_of_range(
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
    module: &mut ObjectModule,
    failure: Option<&str>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::TrapIfShiftCountOutOfRange { count, width, .. } = instruction else {
        return Err(BackendEmitError("Cranelift shift-count guard expected".to_owned()));
    };
    let count = values.get(count).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift shift-count value {} is unavailable", count.0))
    })?;
    let count_type = builder.func.dfg.value_type(count);
    let limit = integer_constant(builder, count_type, i128::from(*width));
    let valid = builder.ins().icmp(IntCC::UnsignedLessThan, count, limit);
    let ok_block = builder.create_block();
    let trap_block = builder.create_block();
    builder.ins().brif(valid, ok_block, &[], trap_block, &[]);
    builder.switch_to_block(trap_block);
    emit_check_failure(module, builder, TrapCode::INTEGER_OVERFLOW, failure)?;
    builder.seal_block(trap_block);
    builder.switch_to_block(ok_block);
    builder.seal_block(ok_block);
    Ok(())
}

/// The index and the capacity are compared at 64 bits, which hold both, or at the 128 bits of the
/// index.
/// REQ-CG-0068
pub(in crate::codegen::cranelift) fn lower_trap_if_array_index_out_of_bounds(
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
    module: &mut ObjectModule,
    failure: Option<&str>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::TrapIfArrayIndexOutOfBounds { index, signed, capacity, .. } =
        instruction
    else {
        return Err(BackendEmitError("Cranelift array-index guard expected".to_owned()));
    };
    let index = values.get(index).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift array-index value {} is unavailable", index.0))
    })?;
    let index = widen_integer(builder, index, (*signed, 64))?;
    let limit =
        integer_constant(builder, builder.func.dfg.value_type(index), i128::from(*capacity));
    let valid = builder.ins().icmp(IntCC::UnsignedLessThan, index, limit);
    let ok_block = builder.create_block();
    let trap_block = builder.create_block();
    builder.ins().brif(valid, ok_block, &[], trap_block, &[]);
    builder.switch_to_block(trap_block);
    emit_check_failure(module, builder, TrapCode::INTEGER_OVERFLOW, failure)?;
    builder.seal_block(trap_block);
    builder.switch_to_block(ok_block);
    builder.seal_block(ok_block);
    Ok(())
}

pub(in crate::codegen::cranelift) fn lower_trap_if_signed_division_overflow(
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
    module: &mut ObjectModule,
    failure: Option<&str>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::TrapIfSignedDivisionOverflow { left, right, width, .. } = instruction
    else {
        return Err(BackendEmitError("Cranelift signed-division guard expected".to_owned()));
    };
    let left = values.get(left).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift division left operand {} is unavailable", left.0))
    })?;
    let right = values.get(right).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift division right operand {} is unavailable", right.0))
    })?;
    let value_type = builder.func.dfg.value_type(left);
    let minimum = integer_constant(builder, value_type, i128::MIN >> (128 - u32::from(*width)));
    let minus_one = integer_constant(builder, value_type, -1);
    let minimum_match = builder.ins().icmp(IntCC::Equal, left, minimum);
    let minus_one_match = builder.ins().icmp(IntCC::Equal, right, minus_one);
    let overflow = builder.ins().band(minimum_match, minus_one_match);
    let ok_block = builder.create_block();
    let trap_block = builder.create_block();
    builder.ins().brif(overflow, trap_block, &[], ok_block, &[]);
    builder.switch_to_block(trap_block);
    emit_check_failure(module, builder, TrapCode::INTEGER_OVERFLOW, failure)?;
    builder.seal_block(trap_block);
    builder.switch_to_block(ok_block);
    builder.seal_block(ok_block);
    Ok(())
}

fn is_signed(ty: BackendValueType) -> bool {
    matches!(ty, BackendValueType::Integer { signed: true, .. })
}

pub(in crate::codegen::cranelift) fn lower_integer_compare(
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::IntegerCompare { result, operation, left, right, signed, .. } =
        instruction
    else {
        return Err(BackendEmitError("Cranelift integer comparison expected".to_owned()));
    };
    let left = values.get(left).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift comparison left operand {} is unavailable", left.0))
    })?;
    let right = values.get(right).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift comparison right operand {} is unavailable", right.0))
    })?;
    let right = coerce_integer_width(builder, right, builder.func.dfg.value_type(left));
    let condition = match (operation, signed) {
        (BackendIntegerCompareOp::LessThan, true) => IntCC::SignedLessThan,
        (BackendIntegerCompareOp::LessEquals, true) => IntCC::SignedLessThanOrEqual,
        (BackendIntegerCompareOp::GreaterThan, true) => IntCC::SignedGreaterThan,
        (BackendIntegerCompareOp::GreaterEquals, true) => IntCC::SignedGreaterThanOrEqual,
        (BackendIntegerCompareOp::Equals, _) => IntCC::Equal,
        (BackendIntegerCompareOp::NotEquals, _) => IntCC::NotEqual,
        (BackendIntegerCompareOp::LessThan, false) => IntCC::UnsignedLessThan,
        (BackendIntegerCompareOp::LessEquals, false) => IntCC::UnsignedLessThanOrEqual,
        (BackendIntegerCompareOp::GreaterThan, false) => IntCC::UnsignedGreaterThan,
        (BackendIntegerCompareOp::GreaterEquals, false) => IntCC::UnsignedGreaterThanOrEqual,
    };
    values.insert(*result, builder.ins().icmp(condition, left, right));
    Ok(())
}

pub(in crate::codegen::cranelift) fn lower_scalar_select(
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::ScalarSelect { result, condition, then_value, else_value, .. } =
        instruction
    else {
        return Err(BackendEmitError("Cranelift scalar select expected".to_owned()));
    };
    let condition = values.get(condition).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift select condition {} is unavailable", condition.0))
    })?;
    let then_value = values.get(then_value).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift select then value {} is unavailable", then_value.0))
    })?;
    let else_value = values.get(else_value).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift select else value {} is unavailable", else_value.0))
    })?;
    values.insert(*result, builder.ins().select(condition, then_value, else_value));
    Ok(())
}

fn coerce_integer_width(
    builder: &mut FunctionBuilder<'_>,
    value: cranelift_codegen::ir::Value,
    target: cranelift_codegen::ir::Type,
) -> cranelift_codegen::ir::Value {
    let source = builder.func.dfg.value_type(value);
    if source == target {
        return value;
    }
    if source.bits() < target.bits() {
        builder.ins().uextend(target, value)
    } else {
        builder.ins().ireduce(target, value)
    }
}

pub(in crate::codegen::cranelift) fn lower_integer_unary(
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
    module: &mut ObjectModule,
    failure: Option<&str>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::IntegerUnary { result, operation, operand, ty, .. } = instruction
    else {
        return Err(BackendEmitError("Cranelift integer unary operation expected".to_owned()));
    };
    let operand = values.get(operand).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift unary operand {} is unavailable", operand.0))
    })?;
    let value = match operation {
        BackendIntegerUnaryOp::Negate => {
            let negated = builder.ins().ineg(operand);
            canonicalize_for(builder, negated, *ty)
        }
        BackendIntegerUnaryOp::TrappingNegate => {
            let carrier = builder.func.dfg.value_type(operand);
            let zero = integer_constant(builder, carrier, 0);
            let (value, overflow) = overflowing_in(
                builder,
                BackendIntegerBinaryOp::TrappingSubtract,
                *ty,
                zero,
                operand,
            );
            check_failed_if(module, builder, overflow, TrapCode::INTEGER_OVERFLOW, failure)?;
            value
        }
        BackendIntegerUnaryOp::LogicalNot => {
            let value_type = builder.func.dfg.value_type(operand);
            let zero = integer_constant(builder, value_type, 0);
            builder.ins().icmp(IntCC::Equal, operand, zero)
        }
        BackendIntegerUnaryOp::BitwiseNot => {
            let complement = builder.ins().bnot(operand);
            canonicalize_for(builder, complement, *ty)
        }
    };
    values.insert(*result, value);
    Ok(())
}
