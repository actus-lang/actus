use std::collections::BTreeMap;

use cranelift_codegen::ir::{AbiParam, InstBuilder};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::{Linkage, Module};
use cranelift_object::ObjectModule;

use crate::codegen::{
    BackendCleanupArgument, BackendCleanupBridge, BackendCleanupOperand, BackendInstruction,
    BackendModule, BackendValueId, LoweredCleanupInstruction,
};

use super::super::aggregate::Declaration;
use crate::codegen::BackendEmitError;

pub(super) fn declare_cleanup_bridges(
    module: &mut ObjectModule,
    backend_module: &BackendModule,
    declarations: &mut BTreeMap<String, Declaration>,
) -> Result<(), BackendEmitError> {
    let bridges = collect_cleanup_bridges(backend_module);
    if needs_aggregate_allocator(backend_module) {
        declare_aggregate_allocator(module, declarations)?;
    }
    for bridge in bridges {
        declare_cleanup_bridge(module, bridge, declarations)?;
    }
    Ok(())
}

fn collect_cleanup_bridges(backend_module: &BackendModule) -> Vec<BackendCleanupBridge> {
    let mut bridges = Vec::new();
    for function in &backend_module.functions {
        // A verb that returns an owned large aggregate releases the block it
        // returns from.
        if let Some(release) = function.return_value.returned_block_release(BackendValueId(0))
            && !bridges.contains(&release.bridge)
        {
            bridges.push(release.bridge);
        }
        for block in &function.blocks {
            for instruction in &block.instructions {
                let Some(operand) = instruction.cleanup_operand() else {
                    continue;
                };
                if !bridges.contains(&operand.bridge) {
                    bridges.push(operand.bridge);
                }
            }
        }
    }
    // The enum release bridge is referenced only by the call of an
    // external that returns a runtime pointer; a `Region` release alone does
    // not use it.
    if backend_module.externals.iter().any(|external| external.runtime_pointer_return) {
        let enum_drop = BackendCleanupBridge::EnumDrop { size: 0 };
        if !bridges.contains(&enum_drop) {
            bridges.push(enum_drop);
        }
    }

    bridges
}

fn needs_aggregate_allocator(backend_module: &BackendModule) -> bool {
    backend_module.functions.iter().any(|function| {
        function.blocks.iter().any(|block| {
            block.instructions.iter().any(|instruction| {
                matches!(instruction, BackendInstruction::AggregateConstruct { layout, .. }
                    | BackendInstruction::AggregateCopy { layout, .. }
                    if layout.size >= crate::codegen::LARGE_AGGREGATE_THRESHOLD)
            })
        })
    })
}

fn declare_aggregate_allocator(
    module: &mut ObjectModule,
    declarations: &mut BTreeMap<String, Declaration>,
) -> Result<(), BackendEmitError> {
    let pointer_type = module.isa().pointer_type();
    let mut signature = module.make_signature();
    signature.params.push(AbiParam::new(pointer_type));
    signature.params.push(AbiParam::new(pointer_type));
    signature.returns.push(AbiParam::new(pointer_type));
    let id = module
        .declare_function(crate::runtime::AGGREGATE_ALLOCATE_SYMBOL, Linkage::Import, &signature)
        .map_err(|error| BackendEmitError(error.to_string()))?;
    declarations.insert(
        crate::runtime::AGGREGATE_ALLOCATE_SYMBOL.to_owned(),
        Declaration {
            id,
            parameter_fragments: vec![1, 1],
            parameter_types: vec![Vec::new(), Vec::new()],
            return_fragments: 1,
            return_slot: None,
            runtime_pointer_return: false,
            niche_pointer_return: false,
            borrowed_view_return: false,
            runtime_result_layout: None,
        },
    );
    Ok(())
}

fn declare_cleanup_bridge(
    module: &mut ObjectModule,
    bridge: BackendCleanupBridge,
    declarations: &mut BTreeMap<String, Declaration>,
) -> Result<(), BackendEmitError> {
    if matches!(bridge, BackendCleanupBridge::PerformanceDrop) {
        return Ok(());
    }
    let symbol = bridge_symbol(bridge);
    if declarations.contains_key(symbol) {
        return Ok(());
    }
    let pointer_type = module.isa().pointer_type();
    let mut signature = module.make_signature();
    signature.params.push(AbiParam::new(pointer_type));
    let parameter_fragments = append_bridge_parameters(&mut signature, bridge, pointer_type);
    let return_fragments = append_bridge_return(&mut signature, bridge);
    let id = module
        .declare_function(symbol, Linkage::Import, &signature)
        .map_err(|error| BackendEmitError(error.to_string()))?;
    declarations.insert(
        symbol.to_owned(),
        Declaration {
            id,
            parameter_types: vec![Vec::new(); parameter_fragments.len()],
            parameter_fragments,
            return_fragments,
            return_slot: None,
            runtime_pointer_return: false,
            niche_pointer_return: false,
            borrowed_view_return: false,
            runtime_result_layout: None,
        },
    );
    Ok(())
}

fn append_bridge_parameters(
    signature: &mut cranelift_codegen::ir::Signature,
    bridge: BackendCleanupBridge,
    pointer_type: cranelift_codegen::ir::Type,
) -> Vec<usize> {
    match bridge {
        BackendCleanupBridge::EnumDrop { .. } => {
            signature.params.push(AbiParam::new(pointer_type));
            vec![1, 1]
        }
        BackendCleanupBridge::AggregateDrop { .. } => {
            signature.params.push(AbiParam::new(pointer_type));
            signature.params.push(AbiParam::new(pointer_type));
            vec![1, 1, 1]
        }
        BackendCleanupBridge::SecureZero { .. } => {
            signature.params.push(AbiParam::new(pointer_type));
            vec![1, 1]
        }
        _ => vec![1],
    }
}

fn append_bridge_return(
    signature: &mut cranelift_codegen::ir::Signature,
    bridge: BackendCleanupBridge,
) -> usize {
    if matches!(bridge, BackendCleanupBridge::RegionDrop) {
        signature.returns.push(AbiParam::new(cranelift_codegen::ir::types::I32));
        1
    } else {
        0
    }
}

pub(super) fn lower_cleanup(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    action: &LoweredCleanupInstruction,
    operand: Option<BackendCleanupOperand>,
    declarations: &BTreeMap<String, Declaration>,
    values: &BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
) -> Result<(), BackendEmitError> {
    if matches!(action, LoweredCleanupInstruction::EndBorrow { .. }) {
        return Ok(());
    }
    let operand = operand
        .ok_or_else(|| BackendEmitError("Cranelift cleanup operand is missing".to_owned()))?;
    let value = values.get(&operand.value).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift cleanup value {} is unavailable", operand.value.0))
    })?;
    let argument = match operand.argument {
        BackendCleanupArgument::Value | BackendCleanupArgument::Address => value,
        BackendCleanupArgument::FieldAddress => {
            let field = operand.field.ok_or_else(|| {
                BackendEmitError("Cranelift field cleanup requires a field sublayout".to_owned())
            })?;
            let field_address = builder.ins().iadd_imm_s(value, i64::from(field.offset));
            if operand.bridge == BackendCleanupBridge::BufferDrop {
                // A buffer field stores the buffer handle, and the runtime
                // releases the handle itself, not the slot that holds it.
                builder.ins().load(
                    module.isa().pointer_type(),
                    cranelift_codegen::ir::MemFlagsData::new(),
                    field_address,
                    0,
                )
            } else {
                field_address
            }
        }
    };
    let symbol = operand.performance_symbol.as_ref().map_or_else(
        || bridge_symbol(operand.bridge).to_owned(),
        |symbol| symbol.as_str().to_owned(),
    );
    let declaration = declarations.get(&symbol).ok_or_else(|| {
        BackendEmitError(format!("Cranelift cleanup bridge `{}` is unavailable", symbol))
    })?;
    let reference = module.declare_func_in_func(declaration.id, builder.func);
    let mut arguments = vec![argument];
    if let BackendCleanupBridge::EnumDrop { size } = operand.bridge {
        arguments.push(builder.ins().iconst(module.isa().pointer_type(), i64::from(size)));
    } else if let BackendCleanupBridge::AggregateDrop { size, alignment } = operand.bridge {
        arguments.push(builder.ins().iconst(module.isa().pointer_type(), i64::from(size)));
        arguments.push(builder.ins().iconst(module.isa().pointer_type(), i64::from(alignment)));
    } else if let BackendCleanupBridge::SecureZero { size } = operand.bridge {
        arguments.push(builder.ins().iconst(module.isa().pointer_type(), i64::from(size)));
    }
    builder.ins().call(reference, &arguments);
    Ok(())
}

fn bridge_symbol(bridge: BackendCleanupBridge) -> &'static str {
    match bridge {
        BackendCleanupBridge::BufferDrop => crate::runtime::BUFFER_DROP_SYMBOL,
        BackendCleanupBridge::RegionDrop => crate::runtime::REGION_DROP_SYMBOL,
        BackendCleanupBridge::EnumDrop { .. } => crate::runtime::ENUM_DROP_SYMBOL,
        BackendCleanupBridge::AggregateDrop { .. } => crate::runtime::AGGREGATE_DROP_SYMBOL,
        BackendCleanupBridge::SecureZero { .. } => crate::runtime::SECURE_ZERO_SYMBOL,
        BackendCleanupBridge::PerformanceDrop => "",
    }
}

/// Lowers a cleanup that runs only when its boolean condition holds, the
/// release of an enum payload that only the active variant owns (ADR-0125).
/// The cleanup gets a block of its own and the instructions that follow
/// continue in a new block that both paths reach.
pub(super) fn lower_conditional_cleanup(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    (condition, action, operand): (
        BackendValueId,
        &LoweredCleanupInstruction,
        BackendCleanupOperand,
    ),
    declarations: &BTreeMap<String, Declaration>,
    values: &BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
) -> Result<(), BackendEmitError> {
    let condition = values.get(&condition).copied().ok_or_else(|| {
        BackendEmitError(format!("Cranelift cleanup condition {} is unavailable", condition.0))
    })?;
    let release = builder.create_block();
    let next = builder.create_block();
    builder.ins().brif(condition, release, &[], next, &[]);
    builder.seal_block(release);
    builder.switch_to_block(release);
    lower_cleanup(module, builder, action, Some(operand), declarations, values)?;
    builder.ins().jump(next, &[]);
    builder.seal_block(next);
    builder.switch_to_block(next);
    Ok(())
}
