//! Reads and writes of storage that exists only when a condition holds: the
//! block of a box (ADR-0147).

use std::collections::BTreeMap;

use cranelift_codegen::ir::{BlockArg, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use cranelift_object::ObjectModule;

use crate::codegen::{BackendEmitError, BackendInstruction, BackendValueId};

fn value_of(
    values: &BTreeMap<BackendValueId, Value>,
    id: BackendValueId,
) -> Result<Value, BackendEmitError> {
    values.get(&id).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift block access value {} is unavailable", id.0))
    })
}

/// REQ-CG-0046: loads a field of a block that exists only when the condition
/// holds, and gives zero otherwise.
pub(super) fn lower_field_load_when(
    module: &ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, Value>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::AggregateFieldLoadWhen { result, condition, base, offset, ty, .. } =
        instruction
    else {
        return Err(BackendEmitError("Cranelift conditional field load expected".to_owned()));
    };
    let (condition, base) = (value_of(values, *condition)?, value_of(values, *base)?);
    let offset = i32::try_from(*offset)
        .map_err(|_| BackendEmitError("Cranelift block offset exceeds i32".to_owned()))?;
    let value_type = super::declarations::scalar_type(module, *ty)?
        .ok_or_else(|| BackendEmitError("Cranelift block load requires a scalar".to_owned()))?;
    let zero = builder.ins().iconst(value_type, 0);
    let taken = builder.create_block();
    let next = builder.create_block();
    let value = builder.append_block_param(next, value_type);
    builder.ins().brif(condition, taken, &[], next, &[BlockArg::Value(zero)]);
    builder.seal_block(taken);
    builder.switch_to_block(taken);
    let loaded = builder.ins().load(value_type, MemFlagsData::new(), base, offset);
    builder.ins().jump(next, &[BlockArg::Value(loaded)]);
    builder.seal_block(next);
    builder.switch_to_block(next);
    values.insert(*result, value);
    Ok(())
}

/// REQ-STD-0019: writes the parts of a value into the zeroed block of a box
/// when the block exists.
pub(super) fn lower_initialize_when(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &BTreeMap<BackendValueId, Value>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::AggregateInitializeWhen { condition, base, fields, .. } = instruction
    else {
        return Err(BackendEmitError("Cranelift conditional initialization expected".to_owned()));
    };
    let (condition, base) = (value_of(values, *condition)?, value_of(values, *base)?);
    let taken = builder.create_block();
    let next = builder.create_block();
    builder.ins().brif(condition, taken, &[], next, &[]);
    builder.seal_block(taken);
    builder.switch_to_block(taken);
    for field in fields {
        super::aggregate::store_aggregate_field(module, builder, base, field, values)?;
    }
    builder.ins().jump(next, &[]);
    builder.seal_block(next);
    builder.switch_to_block(next);
    Ok(())
}
