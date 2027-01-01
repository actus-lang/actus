use std::collections::BTreeSet;

use super::super::abi::{OPTION_NONE, OPTION_SOME};
use super::super::{BackendAggregateField, BackendBlock, BackendBlockId, BackendParameter};
use super::cleanup::validate_cleanup_operand;
use super::{BackendContractError, BackendInstruction, validate_value_type};

/// A place of the frame stands in the entry block: a turn of a loop that made it again would grow
/// the frame.
/// REQ-CG-0121
pub(super) fn validate_instructions(
    entry: BackendBlockId,
    parameters: &[BackendParameter],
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
    super::dominance::validate_cleanup_value_dominance(entry, parameters, blocks)?;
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
        BackendInstruction::Fail { failure, .. } => super::super::abi::validate_failure(failure),
        BackendInstruction::EnumDiscriminant { .. }
        | BackendInstruction::EnumPayload { .. }
        | BackendInstruction::EnumPayloadBinding { .. }
        | BackendInstruction::EnumConstruct { .. } => validate_enum_instruction(instruction),
        BackendInstruction::Cleanup { action, operand, .. } => {
            validate_cleanup_operand(action, operand.clone())
        }
        BackendInstruction::CleanupWhen { action, operand, .. } => {
            validate_cleanup_operand(action, Some(operand.clone()))
        }
        BackendInstruction::EachElement { count, steps, .. } => {
            validate_element_steps(*count, steps)
        }
        BackendInstruction::MemoryCopy { .. }
        | BackendInstruction::StorageZero { .. }
        | BackendInstruction::FrameSlot { .. } => validate_storage_instruction(instruction),
        BackendInstruction::ScalarLoanLoad { ty, .. }
        | BackendInstruction::ScalarLoanStore { ty, .. }
        | BackendInstruction::ScalarLoanMaterialize { ty, .. } => validate_scalar_loan_type(*ty),
        BackendInstruction::ArenaConstruct { .. } | BackendInstruction::ArenaPlace { .. } => {
            validate_arena_instruction(instruction)
        }
        BackendInstruction::AggregateConstruct { .. }
        | BackendInstruction::AggregateInitializeWhen { .. }
        | BackendInstruction::AggregateCopy { .. }
        | BackendInstruction::AggregateFieldLoad { .. }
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

fn validate_element_steps(
    count: u32,
    steps: &[BackendInstruction],
) -> Result<(), BackendContractError> {
    if count == 0 || steps.is_empty() {
        return Err(BackendContractError::InvalidLayout("a repetition for no elements"));
    }
    steps.iter().try_for_each(validate_instruction_kind)
}

fn validate_enum_instruction(instruction: &BackendInstruction) -> Result<(), BackendContractError> {
    match instruction {
        BackendInstruction::EnumDiscriminant { layout, .. } => layout.validate(),
        BackendInstruction::EnumPayload { layout, payload_type, .. }
        | BackendInstruction::EnumPayloadBinding { layout, payload_type, .. } => {
            layout.validate()?;
            validate_value_type(*payload_type)
        }
        BackendInstruction::EnumConstruct { discriminant, layout, payload_type, .. } => {
            validate_enum_construct(*discriminant, *layout, *payload_type)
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
                && !slots.is_empty()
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

fn validate_arena_instruction(
    instruction: &BackendInstruction,
) -> Result<(), BackendContractError> {
    match instruction {
        BackendInstruction::ArenaConstruct { capacity, pointer_width, .. }
            if *capacity == 0 || !matches!(pointer_width, 4 | 8) =>
        {
            Err(BackendContractError::InvalidLayout(
                "arena construction requires non-zero capacity and a 32- or 64-bit pointer",
            ))
        }
        BackendInstruction::ArenaPlace {
            capacity, value_layout, alignment, pointer_width, ..
        } if *capacity == 0
            || *alignment == 0
            || !alignment.is_power_of_two()
            || *alignment != value_layout.alignment
            || !matches!(pointer_width, 4 | 8) =>
        {
            Err(BackendContractError::InvalidLayout("arena placement metadata is invalid"))
        }
        BackendInstruction::ArenaPlace { value_layout, .. } => value_layout.validate(),
        BackendInstruction::ArenaConstruct { .. } => Ok(()),
        _ => Err(BackendContractError::InvalidLayout("arena instruction expected")),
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
        BackendInstruction::AggregateConstruct { layout, fields, .. }
        | BackendInstruction::AggregateInitializeWhen { layout, fields, .. } => {
            validate_aggregate_construct(*layout, fields)
        }
        BackendInstruction::AggregateCopy { layout, .. } => layout.validate(),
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

fn validate_enum_construct(
    discriminant: u32,
    layout: super::BackendEnumLayout,
    payload_type: Option<super::BackendValueType>,
) -> Result<(), BackendContractError> {
    layout.validate()?;
    if layout.niche_pointer {
        if discriminant == OPTION_NONE && payload_type.is_some()
            || discriminant == OPTION_SOME && payload_type.is_none()
        {
            return Err(BackendContractError::InvalidEnumLayout(
                "niche Option constructor payload does not match its variant",
            ));
        }
        return payload_type.map_or(Ok(()), validate_value_type);
    }
    if payload_type.is_some() && layout.payload.is_none() {
        return Err(BackendContractError::InvalidEnumLayout(
            "enum constructor payload does not match its layout",
        ));
    }
    if u64::from(discriminant) >= (1u64 << (u32::from(layout.discriminant_size) * 8)) {
        return Err(BackendContractError::InvalidEnumLayout(
            "enum constructor discriminant does not fit its field",
        ));
    }
    if let Some(payload_type) = payload_type { validate_value_type(payload_type) } else { Ok(()) }
}

fn validate_aggregate_construct(
    layout: super::BackendLayout,
    fields: &[BackendAggregateField],
) -> Result<(), BackendContractError> {
    layout.validate()?;
    // The order of the fields is the order in which their values were made.
    let mut fields = fields.iter().collect::<Vec<_>>();
    fields.sort_by_key(|field| field.offset);
    let mut previous_end = 0u32;
    for field in fields {
        field.layout.validate()?;
        if field.offset % field.layout.alignment != 0 && layout.alignment != 1
            || field.offset > layout.size
            || field.layout.size > layout.size - field.offset
            || field.offset < previous_end
        {
            return Err(BackendContractError::InvalidAggregateInstruction);
        }
        validate_value_type(field.ty)?;
        previous_end = field.offset + field.layout.size;
    }
    Ok(())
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
