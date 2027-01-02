//! Cranelift realisation of the dynamic role instructions (ADR-0017,
//! REQ-CG-0012): the vtable data object, the two-word record of an
//! `abs dynamic` object, and the indirect call through a vtable slot.

use std::collections::BTreeMap;

use cranelift_codegen::ir::{InstBuilder, MemFlagsData, StackSlotData, StackSlotKind, Value};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::{DataDescription, DataId, FuncOrDataId, Linkage, Module};
use cranelift_object::ObjectModule;

use super::super::aggregate::{
    Declaration, collect_call_arguments, handed_slot, prepare_call_arguments, record_call_results,
};
use crate::codegen::BackendEmitError;
use crate::codegen::{BackendInstruction, BackendValueId, SymbolIdentity};

/// REQ-CG-0012: the vtable data object `vtable`, defined once per module with
/// the addresses of `slots` in order.
fn vtable_data(
    module: &mut ObjectModule,
    vtable: &SymbolIdentity,
    slots: &[SymbolIdentity],
    declarations: &BTreeMap<String, Declaration>,
) -> Result<DataId, BackendEmitError> {
    if let Some(FuncOrDataId::Data(existing)) = module.get_name(vtable.as_str()) {
        return Ok(existing);
    }
    let data_id = module
        .declare_data(vtable.as_str(), Linkage::Local, false, false)
        .map_err(|error| BackendEmitError(error.to_string()))?;
    let word = module.isa().pointer_type().bytes();
    let mut description = DataDescription::new();
    description.define(vec![0; word as usize * slots.len()].into_boxed_slice());
    for (index, slot) in slots.iter().enumerate() {
        let function = declarations.get(slot.as_str()).ok_or_else(|| {
            BackendEmitError(format!("Cranelift vtable method `{}` is undeclared", slot.as_str()))
        })?;
        let reference = module.declare_func_in_data(function.id, &mut description);
        description.write_function_addr(index as u32 * word, reference);
    }
    module
        .define_data(data_id, &description)
        .map_err(|error| BackendEmitError(error.to_string()))?;
    Ok(data_id)
}

/// REQ-CG-0012, REQ-CG-0013: stores the data address and the vtable address in a stack
/// record of two words and binds the result to the record.
pub(super) fn lower_object_construct(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    declarations: &BTreeMap<String, Declaration>,
    values: &mut BTreeMap<BackendValueId, Value>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::DynamicObjectConstruct { result, data, vtable, slots, .. } =
        instruction
    else {
        return Err(BackendEmitError("Cranelift dynamic object instruction expected".to_owned()));
    };
    let data_value = values.get(data).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift dynamic object data value {} is unavailable", data.0))
    })?;
    let data_id = vtable_data(module, vtable, slots, declarations)?;
    let pointer = module.isa().pointer_type();
    let word = pointer.bytes();
    let slot = builder.func.create_sized_stack_slot(StackSlotData::new(
        StackSlotKind::ExplicitSlot,
        word * 2,
        word.trailing_zeros() as u8,
    ));
    let record = builder.ins().stack_addr(pointer, slot, 0);
    let table = module.declare_data_in_func(data_id, builder.func);
    let table_address = builder.ins().symbol_value(pointer, table);
    builder.ins().store(MemFlagsData::new(), data_value, record, 0);
    builder.ins().store(MemFlagsData::new(), table_address, record, word as i32);
    values.insert(*result, record);
    Ok(())
}

/// REQ-CG-0012: loads the function in the slot of the vtable of the record at
/// `receiver` and calls it with the data address first and the lowered
/// arguments after it, with the ABI of the declaration of `callee`. The caller that hands the slot
/// of the result over names it before these arguments.
/// REQ-CG-0122
pub(super) fn lower_dynamic_call(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    declarations: &BTreeMap<String, Declaration>,
    (values, aggregate_values): (
        &mut BTreeMap<BackendValueId, Value>,
        &mut BTreeMap<BackendValueId, Vec<Value>>,
    ),
) -> Result<(), BackendEmitError> {
    let BackendInstruction::DynamicCall { callee, receiver, slot, arguments, result, .. } =
        instruction
    else {
        return Err(BackendEmitError("Cranelift dynamic call instruction expected".to_owned()));
    };
    let declaration = declarations.get(callee.as_str()).ok_or_else(|| {
        BackendEmitError(format!("Cranelift call `{}` is undeclared", callee.as_str()))
    })?;
    let record = values.get(receiver).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift dynamic receiver {} is unavailable", receiver.0))
    })?;
    let pointer = module.isa().pointer_type();
    let word = pointer.bytes();
    let data = builder.ins().load(pointer, MemFlagsData::new(), record, 0);
    let table = builder.ins().load(pointer, MemFlagsData::new(), record, word as i32);
    let function = builder.ins().load(pointer, MemFlagsData::new(), table, (slot * word) as i32);
    let (handed, arguments) = handed_slot(declaration, (arguments, result), values)?;
    let mut native_arguments = collect_call_arguments(
        builder,
        callee.as_str(),
        (arguments, 1),
        declaration,
        values,
        aggregate_values,
    )?;
    native_arguments.insert(0, data);
    let (return_slot, native_arguments) = match handed {
        Some(slot) => (None, std::iter::once(slot).chain(native_arguments).collect()),
        None => prepare_call_arguments(module, builder, native_arguments, declaration)?,
    };
    let signature = module.declarations().get_function_decl(declaration.id).signature.clone();
    let signature = builder.import_signature(signature);
    let call = builder.ins().call_indirect(signature, function, &native_arguments);
    record_call_results(builder, call, result, return_slot, declaration, values, aggregate_values)
}
