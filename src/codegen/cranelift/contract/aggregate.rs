use std::collections::BTreeMap;

use cranelift_codegen::ir::{InstBuilder, MemFlagsData};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;
use cranelift_object::ObjectModule;

use super::{arrays, packed};
use crate::codegen::BackendEmitError;
use crate::codegen::{BackendInstruction, BackendValueId, BackendValueType};

/// A slot of the verb's frame for a value of `layout`.
/// REQ-CG-0121
pub(super) fn frame_slot(
    module: &ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    layout: crate::codegen::BackendLayout,
) -> Result<cranelift_codegen::ir::Value, BackendEmitError> {
    let alignment = u8::try_from(layout.alignment)
        .map_err(|_| BackendEmitError("Cranelift aggregate alignment exceeds u8".to_owned()))?;
    let slot = builder.func.create_sized_stack_slot(cranelift_codegen::ir::StackSlotData::new(
        cranelift_codegen::ir::StackSlotKind::ExplicitSlot,
        layout.size,
        alignment.trailing_zeros() as u8,
    ));
    Ok(builder.ins().stack_addr(module.isa().pointer_type(), slot, 0))
}

/// REQ-CG-0123
pub(super) fn zero_initialize_aggregate(
    module: &ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    address: cranelift_codegen::ir::Value,
    layout: crate::codegen::BackendLayout,
) {
    builder.emit_small_memset(
        module.isa().frontend_config(),
        address,
        0u8,
        u64::from(layout.size),
        layout.alignment.trailing_zeros() as u8,
        MemFlagsData::new(),
    );
}

pub(super) fn lower_aggregate_field_load(
    module: &ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::AggregateFieldLoad { result, base, offset, ty, .. } = instruction
    else {
        return Err(BackendEmitError("Cranelift aggregate field load expected".to_owned()));
    };
    let base = values.get(base).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift aggregate base {} is unavailable", base.0))
    })?;
    let offset = i32::try_from(*offset)
        .map_err(|_| BackendEmitError("Cranelift aggregate field offset exceeds i32".to_owned()))?;
    if let BackendValueType::Aggregate { layout }
    | BackendValueType::Enum { layout: crate::codegen::BackendEnumLayout { layout, .. } } = ty
    {
        let source = builder.ins().iadd_imm_s(base, i64::from(offset));
        let _ = (module, layout);
        values.insert(*result, source);
    } else {
        let value_type = super::declarations::scalar_type(module, *ty)?.ok_or_else(|| {
            BackendEmitError("Cranelift aggregate field must have a scalar value type".to_owned())
        })?;
        values.insert(*result, builder.ins().load(value_type, MemFlagsData::new(), base, offset));
    }
    Ok(())
}

pub(super) fn lower_aggregate_field_store(
    module: &ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::AggregateFieldStore { base, offset, value, ty, .. } = instruction
    else {
        return Err(BackendEmitError("Cranelift aggregate field store expected".to_owned()));
    };
    let base = values.get(base).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift aggregate base {} is unavailable", base.0))
    })?;
    let value = values.get(value).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift aggregate field value {} is unavailable", value.0))
    })?;
    let offset = i32::try_from(*offset)
        .map_err(|_| BackendEmitError("Cranelift aggregate field offset exceeds i32".to_owned()))?;
    if let BackendValueType::Aggregate { layout }
    | BackendValueType::Enum { layout: crate::codegen::BackendEnumLayout { layout, .. } } = ty
    {
        let destination = builder.ins().iadd_imm_s(base, i64::from(offset));
        let alignment = u8::try_from(layout.alignment).map_err(|_| {
            BackendEmitError("Cranelift aggregate field alignment exceeds u8".to_owned())
        })?;
        builder.emit_small_memory_copy(
            module.isa().frontend_config(),
            destination,
            value,
            u64::from(layout.size),
            alignment,
            alignment,
            false,
            MemFlagsData::new(),
        );
    } else {
        let value_type = super::declarations::scalar_type(module, *ty)?.ok_or_else(|| {
            BackendEmitError("Cranelift aggregate field must have a scalar value type".to_owned())
        })?;
        if builder.func.dfg.value_type(value) != value_type {
            return Err(BackendEmitError(
                "Cranelift aggregate field store type mismatch".to_owned(),
            ));
        }
        builder.ins().store(MemFlagsData::new(), value, base, offset);
    }
    Ok(())
}

pub(super) fn lower_aggregate_field_instruction(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
) -> Result<(), BackendEmitError> {
    match instruction {
        BackendInstruction::AggregateFieldLoad { .. } => {
            lower_aggregate_field_load(module, builder, instruction, values)
        }
        BackendInstruction::AggregateFieldStore { .. } => {
            lower_aggregate_field_store(module, builder, instruction, values)
        }
        _ => Err(BackendEmitError("Cranelift aggregate field instruction expected".to_owned())),
    }
}

pub(super) fn lower_aggregate_instruction(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
) -> Result<(), BackendEmitError> {
    match instruction {
        BackendInstruction::AggregateFieldLoad { .. }
        | BackendInstruction::AggregateFieldStore { .. } => {
            lower_aggregate_field_instruction(module, builder, instruction, values)
        }
        BackendInstruction::PackedFieldLoad { .. } => {
            packed::lower_packed_field_load(module, builder, instruction, values)
        }
        BackendInstruction::PackedFieldStore { .. } => {
            packed::lower_packed_field_store(module, builder, instruction, values)
        }
        BackendInstruction::ArrayElementLoad { .. } => {
            arrays::lower_array_element_load(module, builder, instruction, values)
        }
        BackendInstruction::ArrayElementStore { .. } => {
            arrays::lower_array_element_store(module, builder, instruction, values)
        }
        _ => Err(BackendEmitError("Cranelift aggregate instruction expected".to_owned())),
    }
}
