use std::collections::BTreeSet;

use super::super::{BackendBlock, BackendBlockId};
use super::{BackendContractError, BackendInstruction, validate_value_type};

/// A place of the frame stands in the entry block: a turn of a loop that made it again would grow
/// the frame.
/// REQ-CG-0121
pub(super) fn validate_instructions(
    entry: BackendBlockId,
    blocks: &[BackendBlock],
    block_ids: &BTreeSet<BackendBlockId>,
) -> Result<(), BackendContractError> {
    for block in blocks {
        for instruction in &block.instructions {
            if block.id != entry && matches!(instruction, BackendInstruction::FrameSlot { .. }) {
                return Err(BackendContractError::FrameSlotOutsideEntry);
            }
            validate_instruction(instruction, blocks, block_ids)?;
        }
    }
    Ok(())
}

fn validate_instruction(
    instruction: &BackendInstruction,
    blocks: &[BackendBlock],
    block_ids: &BTreeSet<BackendBlockId>,
) -> Result<(), BackendContractError> {
    if let Some(result) = validate_control_flow(instruction, blocks, block_ids) {
        return result;
    }
    validate_instruction_kind(instruction)
}

fn validate_instruction_kind(instruction: &BackendInstruction) -> Result<(), BackendContractError> {
    match instruction {
        BackendInstruction::Constant { ty, .. }
            if !matches!(
                ty,
                super::BackendValueType::Bool | super::BackendValueType::Integer { .. }
            ) =>
        {
            Err(BackendContractError::InvalidValueType)
        }
        BackendInstruction::StringLiteral { .. } => Ok(()),
        BackendInstruction::Call { callee, .. } if callee.as_str().is_empty() => {
            Err(BackendContractError::InvalidCallSymbol)
        }
        BackendInstruction::DynamicObjectConstruct { .. }
        | BackendInstruction::DynamicCall { .. } => validate_dynamic_instruction(instruction),
        BackendInstruction::TrapIfArrayIndexOutOfBounds { capacity, .. } if *capacity == 0 => {
            Err(BackendContractError::InvalidLayout("array index guard requires non-zero capacity"))
        }
        BackendInstruction::MemoryCopy { .. }
        | BackendInstruction::StorageZero { .. }
        | BackendInstruction::FrameSlot { .. } => validate_storage_instruction(instruction),
        BackendInstruction::ScalarLoanLoad { ty, .. }
        | BackendInstruction::ScalarLoanStore { ty, .. }
        | BackendInstruction::ScalarLoanMaterialize { ty, .. } => validate_scalar_loan_type(*ty),
        BackendInstruction::AggregateFieldLoad { .. }
        | BackendInstruction::AggregateFieldStore { .. }
        | BackendInstruction::ArrayElementLoad { .. } => {
            validate_aggregate_instruction(instruction)
        }
        _ => Ok(()),
    }
}

fn validate_storage_instruction(
    instruction: &BackendInstruction,
) -> Result<(), BackendContractError> {
    match instruction {
        BackendInstruction::FrameSlot { layout, .. } => layout.validate(),
        BackendInstruction::MemoryCopy { size, alignment, .. }
            if *size == 0 || !alignment.is_power_of_two() || size % alignment != 0 =>
        {
            Err(BackendContractError::InvalidMemoryCopy)
        }
        BackendInstruction::StorageZero { size, alignment, .. }
            if *size == 0 || !alignment.is_power_of_two() =>
        {
            Err(BackendContractError::InvalidStorageZero)
        }
        _ => Ok(()),
    }
}

/// REQ-CG-0012: a dynamic object names a vtable and gives it one or more
/// slots that are performances, and a dynamic call is typed by a performance.
fn validate_dynamic_instruction(
    instruction: &BackendInstruction,
) -> Result<(), BackendContractError> {
    let performance = crate::codegen::SymbolKind::Performance;
    let valid = match instruction {
        BackendInstruction::DynamicObjectConstruct { vtable, slots, .. } => {
            vtable.kind() == crate::codegen::SymbolKind::Vtable
                && slots.iter().all(|slot| slot.kind() == performance)
        }
        BackendInstruction::DynamicCall { callee, .. } => callee.kind() == performance,
        _ => true,
    };
    valid.then_some(()).ok_or(BackendContractError::InvalidDynamicInstruction)
}

fn validate_scalar_loan_type(ty: super::BackendValueType) -> Result<(), BackendContractError> {
    if matches!(
        ty,
        super::BackendValueType::Bool
            | super::BackendValueType::Integer { .. }
            | super::BackendValueType::Float { .. }
            | super::BackendValueType::Pointer
            | super::BackendValueType::Region { .. }
            | super::BackendValueType::NichePointerOption { .. }
    ) {
        validate_value_type(ty)
    } else {
        Err(BackendContractError::InvalidValueType)
    }
}

fn validate_control_flow(
    instruction: &BackendInstruction,
    blocks: &[BackendBlock],
    block_ids: &BTreeSet<BackendBlockId>,
) -> Option<Result<(), BackendContractError>> {
    match instruction {
        BackendInstruction::Branch {
            then_block,
            else_block,
            then_arguments,
            else_arguments,
            ..
        } => Some(validate_branch_edges(
            blocks,
            block_ids,
            *then_block,
            then_arguments,
            *else_block,
            else_arguments,
        )),
        BackendInstruction::Jump { target, arguments, .. } => {
            Some(validate_jump_edge(blocks, block_ids, *target, arguments))
        }
        _ => None,
    }
}

fn validate_branch_edges(
    blocks: &[BackendBlock],
    block_ids: &BTreeSet<BackendBlockId>,
    then_block: BackendBlockId,
    then_arguments: &[super::BackendEdgeArgument],
    else_block: BackendBlockId,
    else_arguments: &[super::BackendEdgeArgument],
) -> Result<(), BackendContractError> {
    if !block_ids.contains(&then_block) || !block_ids.contains(&else_block) {
        return Err(BackendContractError::InvalidBlockReference);
    }
    validate_edge(blocks, then_block, then_arguments)?;
    validate_edge(blocks, else_block, else_arguments)
}

fn validate_jump_edge(
    blocks: &[BackendBlock],
    block_ids: &BTreeSet<BackendBlockId>,
    target: BackendBlockId,
    arguments: &[super::BackendEdgeArgument],
) -> Result<(), BackendContractError> {
    if !block_ids.contains(&target) {
        return Err(BackendContractError::InvalidBlockReference);
    }
    validate_edge(blocks, target, arguments)
}

fn validate_edge(
    blocks: &[BackendBlock],
    target: super::BackendBlockId,
    arguments: &[super::BackendEdgeArgument],
) -> Result<(), BackendContractError> {
    let block = blocks
        .iter()
        .find(|block| block.id == target)
        .ok_or(BackendContractError::InvalidBlockReference)?;
    super::validate_edge_arguments(&block.parameters, arguments)
}

/// REQ-CG-0064: a value without bytes is copied like every other value.
fn validate_aggregate_instruction(
    instruction: &BackendInstruction,
) -> Result<(), BackendContractError> {
    match instruction {
        BackendInstruction::AggregateFieldLoad {
            aggregate_layout,
            offset,
            field_layout,
            ty,
            ..
        } => validate_aggregate_field_load(*aggregate_layout, *offset, *field_layout, *ty),
        BackendInstruction::AggregateFieldStore {
            aggregate_layout,
            offset,
            field_layout,
            ty,
            ..
        } => validate_aggregate_field_store(*aggregate_layout, *offset, *field_layout, *ty),
        BackendInstruction::ArrayElementLoad {
            aggregate_layout,
            element_layout,
            element_type,
            capacity,
            ..
        } => validate_array_element_load(
            *aggregate_layout,
            *element_layout,
            *element_type,
            *capacity,
        ),
        BackendInstruction::ArrayElementStore {
            aggregate_layout,
            element_layout,
            element_type,
            capacity,
            ..
        } => validate_array_element_store(
            *aggregate_layout,
            *element_layout,
            *element_type,
            *capacity,
        ),
        _ => Ok(()),
    }
}

fn validate_array_element_load(
    aggregate_layout: super::BackendLayout,
    element_layout: super::BackendLayout,
    element_type: super::BackendValueType,
    capacity: u32,
) -> Result<(), BackendContractError> {
    aggregate_layout.validate()?;
    element_layout.validate()?;
    if capacity == 0
        || u64::from(element_layout.size) * u64::from(capacity) != u64::from(aggregate_layout.size)
    {
        return Err(BackendContractError::InvalidLayout(
            "array element load does not match aggregate capacity",
        ));
    }
    validate_value_type(element_type)
}

fn validate_array_element_store(
    aggregate_layout: super::BackendLayout,
    element_layout: super::BackendLayout,
    element_type: super::BackendValueType,
    capacity: u32,
) -> Result<(), BackendContractError> {
    validate_array_element_load(aggregate_layout, element_layout, element_type, capacity)
}

fn validate_aggregate_field_load(
    aggregate_layout: super::BackendLayout,
    offset: u32,
    field_layout: super::BackendLayout,
    ty: super::BackendValueType,
) -> Result<(), BackendContractError> {
    aggregate_layout.validate()?;
    field_layout.validate()?;
    if ty == super::BackendValueType::Unit
        || (!offset.is_multiple_of(field_layout.alignment) && aggregate_layout.alignment != 1)
        || offset > aggregate_layout.size
        || field_layout.size > aggregate_layout.size - offset
    {
        return Err(BackendContractError::InvalidAggregateFieldAccess);
    }
    Ok(())
}

fn validate_aggregate_field_store(
    aggregate_layout: super::BackendLayout,
    offset: u32,
    field_layout: super::BackendLayout,
    ty: super::BackendValueType,
) -> Result<(), BackendContractError> {
    aggregate_layout.validate()?;
    field_layout.validate()?;
    if ty == super::BackendValueType::Unit
        || (!offset.is_multiple_of(field_layout.alignment) && aggregate_layout.alignment != 1)
        || offset > aggregate_layout.size
        || field_layout.size > aggregate_layout.size - offset
    {
        return Err(BackendContractError::InvalidAggregateFieldAccess);
    }
    Ok(())
}
