use std::collections::BTreeMap;

use cranelift_codegen::ir::{InstBuilder, MemFlagsData, Type, Value, types};
use cranelift_frontend::FunctionBuilder;
use cranelift_object::ObjectModule;

use crate::codegen::{
    BackendEmitError, BackendInstruction, BackendLayout, BackendValueId, BackendValueType,
};

pub(super) fn lower_packed_field_load(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, Value>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::PackedFieldLoad {
        result,
        base,
        storage_layout,
        bit_offset,
        width,
        big_endian,
        ty,
        ..
    } = instruction
    else {
        return Err(BackendEmitError("Cranelift packed field load expected".to_owned()));
    };
    let base = values.get(base).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift packed field base {} is unavailable", base.0))
    })?;
    let storage_type = packed_storage_type(*storage_layout, *bit_offset, *width)?;
    let mut storage = builder.ins().load(storage_type, MemFlagsData::new(), base, 0);
    if *big_endian && storage_type.bits() > 8 {
        storage = builder.ins().bswap(storage);
    }
    let shifted = if *bit_offset == 0 {
        storage
    } else {
        let shift = builder.ins().iconst(storage_type, i64::from(*bit_offset));
        builder.ins().ushr(storage, shift)
    };
    let mask = packed_mask(builder, builder.func.dfg.value_type(shifted), *width)?;
    let extracted = builder.ins().band(shifted, mask);
    let target_type = super::declarations::scalar_type(module, *ty)?
        .ok_or_else(|| BackendEmitError("Cranelift packed field must be scalar".to_owned()))?;
    let extracted = coerce_integer(builder, extracted, target_type);
    let extracted = sign_extend_packed_value(builder, extracted, target_type, *width, *ty);
    values.insert(*result, extracted);
    Ok(())
}

pub(super) fn lower_packed_field_store(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, Value>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::PackedFieldStore {
        base,
        storage_layout,
        bit_offset,
        width,
        big_endian,
        value,
        ty,
        ..
    } = instruction
    else {
        return Err(BackendEmitError("Cranelift packed field store expected".to_owned()));
    };
    let base = values.get(base).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift packed field base {} is unavailable", base.0))
    })?;
    let value = values.get(value).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift packed field value {} is unavailable", value.0))
    })?;
    let storage_type = packed_storage_type(*storage_layout, *bit_offset, *width)?;
    let mut current = builder.ins().load(storage_type, MemFlagsData::new(), base, 0);
    if *big_endian && storage_type.bits() > 8 {
        current = builder.ins().bswap(current);
    }
    let current_type = builder.func.dfg.value_type(current);
    let mask = packed_mask(builder, current_type, *width)?;
    let shift = builder.ins().iconst(current_type, i64::from(*bit_offset));
    let shifted_mask = if *bit_offset == 0 { mask } else { builder.ins().ishl(mask, shift) };
    let inverse = builder.ins().bnot(shifted_mask);
    let cleared = builder.ins().band(current, inverse);
    let _ = module;
    let value = coerce_integer(builder, value, current_type);
    let value = builder.ins().band(value, mask);
    let value = if *bit_offset == 0 { value } else { builder.ins().ishl(value, shift) };
    let mut updated = builder.ins().bor(cleared, value);
    if *big_endian && storage_type.bits() > 8 {
        updated = builder.ins().bswap(updated);
    }
    builder.ins().store(MemFlagsData::new(), updated, base, 0);
    let _ = ty;
    Ok(())
}

/// The type of the storage of a pack, which every access reads or writes as a whole: a narrower or
/// a wider one could reach beyond its last byte.
/// REQ-CG-0075
fn packed_storage_type(
    layout: BackendLayout,
    bit_offset: u16,
    width: u8,
) -> Result<Type, BackendEmitError> {
    if u32::from(bit_offset) + u32::from(width) > layout.size.saturating_mul(8) {
        return Err(BackendEmitError("Cranelift packed field exceeds storage layout".to_owned()));
    }
    match layout.size {
        1 => Ok(types::I8),
        2 => Ok(types::I16),
        4 => Ok(types::I32),
        8 => Ok(types::I64),
        _ => {
            Err(BackendEmitError("Cranelift packed storage must be 1, 2, 4, or 8 bytes".to_owned()))
        }
    }
}

fn packed_mask(
    builder: &mut FunctionBuilder<'_>,
    ty: Type,
    width: u8,
) -> Result<Value, BackendEmitError> {
    let mask = u64::MAX.checked_shr(64 - u32::from(width)).unwrap_or(0);
    Ok(builder.ins().iconst(ty, mask.cast_signed()))
}

fn coerce_integer(builder: &mut FunctionBuilder<'_>, value: Value, target: Type) -> Value {
    let source = builder.func.dfg.value_type(value);
    if source == target {
        value
    } else if source.bits() < target.bits() {
        builder.ins().uextend(target, value)
    } else {
        builder.ins().ireduce(target, value)
    }
}

fn sign_extend_packed_value(
    builder: &mut FunctionBuilder<'_>,
    value: Value,
    target: Type,
    width: u8,
    ty: BackendValueType,
) -> Value {
    let signed = matches!(ty, BackendValueType::Integer { signed: true, .. });
    if !signed || u32::from(width) >= target.bits() {
        return value;
    }
    let shift_amount = target.bits() - u32::from(width);
    let shift = builder.ins().iconst(target, i64::from(shift_amount));
    let shifted = builder.ins().ishl(value, shift);
    builder.ins().sshr(shifted, shift)
}
