use std::collections::BTreeMap;

use cranelift_codegen::ir::{Block, InstBuilder, TrapCode};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;
use cranelift_module::{DataDescription, Linkage};
use cranelift_object::ObjectModule;

use super::super::aggregate::{Declaration, lower_call};
use super::super::numeric;
use super::{aggregate, arena, cleanup, dynamic, enums, returns};
use crate::codegen::BackendEmitError;
use crate::codegen::{BackendFunction, BackendInstruction, BackendValueId};

type ValueMap = BTreeMap<BackendValueId, cranelift_codegen::ir::Value>;
type AggregateValueMap = BTreeMap<BackendValueId, Vec<cranelift_codegen::ir::Value>>;

pub(super) struct LoweringState<'a> {
    pub(super) declarations: &'a BTreeMap<String, Declaration>,
    pub(super) blocks: &'a BTreeMap<crate::codegen::BackendBlockId, Block>,
    pub(super) return_slot: Option<cranelift_codegen::ir::Value>,
    pub(super) values: &'a mut ValueMap,
    pub(super) aggregate_values: &'a mut AggregateValueMap,
    pub(super) function: &'a BackendFunction,
    pub(super) runtime_checks: &'a crate::codegen::RuntimeCheckReporting,
}

pub(super) fn lower_instruction(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    state: &mut LoweringState<'_>,
) -> Result<(), BackendEmitError> {
    match instruction {
        BackendInstruction::Constant { .. }
        | BackendInstruction::FloatConstant { .. }
        | BackendInstruction::StringLiteral { .. }
        | BackendInstruction::IntegerBinary { .. }
        | BackendInstruction::IntegerCast { .. }
        | BackendInstruction::FloatCast { .. }
        | BackendInstruction::TrapIfZero { .. }
        | BackendInstruction::TrapIfSignedDivisionOverflow { .. }
        | BackendInstruction::TrapIfShiftCountOutOfRange { .. }
        | BackendInstruction::TrapIfArrayIndexOutOfBounds { .. }
        | BackendInstruction::TrapIfBufferIndexOutOfBounds { .. }
        | BackendInstruction::IntegerCompare { .. }
        | BackendInstruction::ScalarSelect { .. }
        | BackendInstruction::FloatCompare { .. }
        | BackendInstruction::FloatNegate { .. }
        | BackendInstruction::IntegerUnary { .. }
        | BackendInstruction::MemoryCopy { .. }
        | BackendInstruction::ScalarLoanLoad { .. }
        | BackendInstruction::ScalarLoanStore { .. }
        | BackendInstruction::ScalarLoanMaterialize { .. } => {
            let failure = state.runtime_checks.failure(instruction);
            let scalar = ScalarState { function: state.function, failure: failure.as_deref() };
            lower_scalar(module, builder, instruction, &scalar, state.values)
        }
        _ => lower_non_scalar(module, builder, instruction, state),
    }
}

fn lower_non_scalar(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    state: &mut LoweringState<'_>,
) -> Result<(), BackendEmitError> {
    match instruction {
        BackendInstruction::ArenaConstruct { .. } | BackendInstruction::ArenaPlace { .. } => {
            let failure = state.runtime_checks.failure(instruction);
            arena::lower(module, builder, instruction, state.values, failure.as_deref())
        }
        BackendInstruction::EnumDiscriminant { .. }
        | BackendInstruction::EnumPayload { .. }
        | BackendInstruction::EnumPayloadBinding { .. }
        | BackendInstruction::EnumConstruct { .. } => {
            enums::lower(module, builder, instruction, state.values)
        }
        BackendInstruction::Call { .. } => lower_call(
            module,
            builder,
            instruction,
            state.declarations,
            state.values,
            state.aggregate_values,
        ),
        BackendInstruction::EachElement { .. } => {
            super::each_element::lower(module, builder, instruction, state)
        }
        BackendInstruction::DynamicObjectConstruct { .. }
        | BackendInstruction::DynamicCall { .. } => {
            lower_dynamic(module, builder, instruction, state)
        }
        BackendInstruction::Branch { .. } | BackendInstruction::Jump { .. } => {
            cf(builder, instruction, state.blocks, state.values)
        }
        BackendInstruction::Return { .. }
        | BackendInstruction::Fail { .. }
        | BackendInstruction::Trap { .. }
        | BackendInstruction::Cleanup { .. }
        | BackendInstruction::CleanupWhen { .. } => {
            lower_termination(module, builder, instruction, state)
        }
        BackendInstruction::FrameSlot { .. }
        | BackendInstruction::ReturnSlotAddress { .. }
        | BackendInstruction::StorageZero { .. } => {
            lower_storage(module, builder, instruction, state)
        }
        _ if is_aggregate_instruction(instruction) => aggregate::lower_aggregate_instruction(
            module,
            builder,
            instruction,
            state.declarations,
            state.values,
        ),
        _ => unreachable!("Cranelift instruction dispatch is exhaustive"),
    }
}

/// The places that the function writes its values to.
/// REQ-CG-0121, REQ-CG-0122, REQ-CG-0123
fn lower_storage(
    module: &ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    state: &mut LoweringState<'_>,
) -> Result<(), BackendEmitError> {
    match instruction {
        BackendInstruction::FrameSlot { result, layout, .. } => {
            let slot = aggregate::frame_slot(module, builder, *layout)?;
            state.values.insert(*result, slot);
            Ok(())
        }
        BackendInstruction::ReturnSlotAddress { result, .. } => {
            let slot = state.return_slot;
            let slot = slot.ok_or_else(|| {
                BackendEmitError("Cranelift function has no return slot".to_owned())
            })?;
            state.values.insert(*result, slot);
            Ok(())
        }
        BackendInstruction::StorageZero { address, size, alignment, .. } => {
            let address = state.values.get(address).copied().ok_or_else(|| {
                BackendEmitError(format!("Cranelift zeroed address {} is unavailable", address.0))
            })?;
            let layout = crate::codegen::BackendLayout { size: *size, alignment: *alignment };
            aggregate::zero_initialize_aggregate(module, builder, address, layout);
            Ok(())
        }
        _ => Err(BackendEmitError("Cranelift storage instruction expected".to_owned())),
    }
}

/// REQ-CG-0012: the record of a dynamic object, and a call through its vtable.
fn lower_dynamic(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    state: &mut LoweringState<'_>,
) -> Result<(), BackendEmitError> {
    match instruction {
        BackendInstruction::DynamicObjectConstruct { .. } => dynamic::lower_object_construct(
            module,
            builder,
            instruction,
            state.declarations,
            state.values,
        ),
        _ => dynamic::lower_dynamic_call(
            module,
            builder,
            instruction,
            state.declarations,
            (state.values, state.aggregate_values),
        ),
    }
}

fn is_aggregate_instruction(instruction: &BackendInstruction) -> bool {
    matches!(
        instruction,
        BackendInstruction::AggregateConstruct { .. }
            | BackendInstruction::AggregateCopy { .. }
            | BackendInstruction::AggregateFieldLoad { .. }
            | BackendInstruction::AggregateFieldStore { .. }
            | BackendInstruction::AggregateFieldLoadWhen { .. }
            | BackendInstruction::AggregateInitializeWhen { .. }
            | BackendInstruction::PackedFieldLoad { .. }
            | BackendInstruction::PackedFieldStore { .. }
            | BackendInstruction::ArrayElementLoad { .. }
            | BackendInstruction::ArrayElementStore { .. }
    )
}

fn cf(
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    blocks: &BTreeMap<crate::codegen::BackendBlockId, Block>,
    values: &mut ValueMap,
) -> Result<(), BackendEmitError> {
    match instruction {
        BackendInstruction::Branch { .. } => {
            super::control_flow::lower_branch(builder, instruction, blocks, values)
        }
        BackendInstruction::Jump { .. } => {
            super::control_flow::lower_jump(builder, instruction, blocks, values)
        }
        _ => Err(BackendEmitError("Cranelift control-flow instruction expected".to_owned())),
    }
}

/// The function a scalar instruction belongs to and the message its failed
/// runtime check reports, or `None` when it traps (ADR-0117).
struct ScalarState<'a> {
    function: &'a BackendFunction,
    failure: Option<&'a str>,
}

fn lower_scalar(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    scalar: &ScalarState<'_>,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
) -> Result<(), BackendEmitError> {
    let failure = scalar.failure;
    match instruction {
        BackendInstruction::Constant { .. } => {
            super::scalar::lower_constant(module, builder, instruction, values)
        }
        BackendInstruction::FloatConstant { .. } => {
            super::scalar::lower_float_constant(builder, instruction, values)
        }
        BackendInstruction::StringLiteral { result, value, .. } => {
            lower_string_literal(module, builder, scalar.function, *result, value, values)
        }
        BackendInstruction::IntegerBinary { .. } => {
            numeric::lower_integer_binary(builder, instruction, values, module, failure)
        }
        BackendInstruction::IntegerCast { .. } => {
            numeric::lower_integer_cast(builder, instruction, values, module, failure)
        }
        BackendInstruction::FloatCast { .. } => {
            super::scalar::lower_float_cast(builder, instruction, values)
        }
        BackendInstruction::TrapIfZero { .. }
        | BackendInstruction::TrapIfSignedDivisionOverflow { .. }
        | BackendInstruction::TrapIfShiftCountOutOfRange { .. }
        | BackendInstruction::TrapIfArrayIndexOutOfBounds { .. }
        | BackendInstruction::TrapIfBufferIndexOutOfBounds { .. } => {
            super::scalar::lower_guard(builder, instruction, values, module, failure)
        }
        BackendInstruction::IntegerCompare { .. } => {
            numeric::lower_integer_compare(builder, instruction, values)
        }
        BackendInstruction::ScalarSelect { .. } => {
            numeric::lower_scalar_select(builder, instruction, values)
        }
        BackendInstruction::FloatCompare { .. } | BackendInstruction::FloatNegate { .. } => {
            numeric::lower_float_operation(builder, instruction, values)
        }
        BackendInstruction::IntegerUnary { .. } => {
            numeric::lower_integer_unary(builder, instruction, values, module, failure)
        }
        BackendInstruction::MemoryCopy { .. } => {
            super::scalar::lower_memory_copy(module, builder, instruction, values)
        }
        BackendInstruction::ScalarLoanLoad { .. }
        | BackendInstruction::ScalarLoanStore { .. }
        | BackendInstruction::ScalarLoanMaterialize { .. } => {
            super::scalar::lower_scalar_loan(module, builder, instruction, values)
        }
        _ => Err(BackendEmitError("Cranelift scalar instruction expected".to_owned())),
    }
}

fn lower_string_literal(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    function: &BackendFunction,
    result: BackendValueId,
    value: &str,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
) -> Result<(), BackendEmitError> {
    // Value ids are local to a function. Include the function symbol so data
    // declarations remain unique when several contract functions share one
    // native object module.
    let symbol = format!("actus__data_string_5f{}_5f{}", result.0, function.symbol.as_str());
    let data_id = module
        .declare_data(&symbol, Linkage::Local, false, false)
        .map_err(|error| BackendEmitError(error.to_string()))?;
    let mut description = DataDescription::new();
    description.define(format!("{value}\0").into_bytes().into_boxed_slice());
    module
        .define_data(data_id, &description)
        .map_err(|error| BackendEmitError(error.to_string()))?;
    let global = module.declare_data_in_func(data_id, builder.func);
    let pointer = builder.ins().symbol_value(module.isa().pointer_type(), global);
    values.insert(result, pointer);
    Ok(())
}

fn lower_termination(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    state: &mut LoweringState<'_>,
) -> Result<(), BackendEmitError> {
    match instruction {
        BackendInstruction::Return { value: Some(value), .. }
            if let Some(release) = state.function.return_value.returned_block_release(*value) =>
        {
            returns::lower_owned_heap_return(module, builder, *value, release, state)
        }
        BackendInstruction::Return { .. } => returns::lower_return(
            module,
            builder,
            instruction,
            state.function,
            state.return_slot,
            state.values,
            state.aggregate_values,
        ),
        BackendInstruction::Fail { .. } => returns::lower_failure(
            module.isa().pointer_type(),
            builder,
            instruction,
            state.return_slot,
            state.values,
        ),
        BackendInstruction::Trap { .. } => super::super::checks::emit_check_failure(
            module,
            builder,
            TrapCode::unwrap_user(1),
            state.runtime_checks.failure(instruction).as_deref(),
        ),
        BackendInstruction::Cleanup { action, operand, .. } => cleanup::lower_cleanup(
            module,
            builder,
            action,
            operand.clone(),
            state.declarations,
            state.values,
        ),
        BackendInstruction::CleanupWhen { condition, action, operand, .. } => {
            cleanup::lower_conditional_cleanup(
                module,
                builder,
                (*condition, action, operand.clone()),
                state.declarations,
                state.values,
            )
        }
        _ => Err(BackendEmitError("Cranelift termination instruction expected".to_owned())),
    }
}
