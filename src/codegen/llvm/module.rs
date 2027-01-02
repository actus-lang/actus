use std::collections::BTreeMap;
use std::ffi::CString;

use llvm_sys::core::{
    LLVMAppendBasicBlockInContext, LLVMCreateBuilderInContext, LLVMDisposeBuilder,
    LLVMPointerTypeInContext,
};
use llvm_sys::prelude::{
    LLVMBasicBlockRef, LLVMBuilderRef, LLVMContextRef, LLVMModuleRef, LLVMValueRef,
};

use super::super::{
    BackendBlockId, BackendBlockParameter, BackendEmitError, BackendFunction, BackendModule,
    BackendValueId, BackendValueType,
};
use super::context::{LlvmContext, LlvmModule};
use super::control_flow::{BlockParameters, ModuleEmission, emit_blocks};
use super::declarations::{
    FunctionDeclaration, apply_freestanding_attributes, declare_cleanup_bridge, declare_function,
};
use crate::codegen::{BackendCleanupBridge, BackendInstruction};
use crate::target::{EntryContract, TargetSpec};

/// Lowers `module` for `target`, or, without one, as text for the tests of the
/// instructions it has, for a hosted 64-bit target.
pub(super) fn lower_module(
    module: &BackendModule,
    target: Option<&TargetSpec>,
) -> Result<(LlvmContext, LlvmModule), BackendEmitError> {
    module.validate().map_err(|error| BackendEmitError(error.to_string()))?;
    let context = LlvmContext::new()?;
    let module_name = CString::new("actus.module")
        .map_err(|_| BackendEmitError("LLVM module name contains NUL".to_owned()))?;
    let owned_module = LlvmModule::new(context.raw, module_name.as_ptr())?;
    let pointer_width = target.map_or(64, |target| target.pointer_width.bits());
    let entry_contract = target.map_or(EntryContract::Hosted, TargetSpec::entry_contract);
    if let Some(target) = target {
        super::object::set_target(owned_module.raw, target)?;
    }
    let declarations =
        declare_module_functions(context.raw, owned_module.raw, module, pointer_width)?;
    if entry_contract == EntryContract::Freestanding {
        for declaration in declarations.values() {
            apply_freestanding_attributes(context.raw, declaration.value)?;
        }
    }
    let emission = ModuleEmission {
        pointer_width,
        declarations: &declarations,
        runtime_checks: &module.runtime_checks,
    };
    for function in &module.functions {
        let declaration = declarations
            .get(function.symbol.as_str())
            .copied()
            .ok_or_else(|| BackendEmitError("LLVM function declaration is missing".to_owned()))?;
        emit_function(context.raw, &emission, function, declaration)?;
    }
    Ok((context, owned_module))
}

fn declare_module_functions(
    context: LLVMContextRef,
    module: LLVMModuleRef,
    backend_module: &BackendModule,
    pointer_width: u8,
) -> Result<BTreeMap<String, FunctionDeclaration>, BackendEmitError> {
    let mut declarations = BTreeMap::new();
    declare_external_functions(context, module, backend_module, &mut declarations)?;
    let bridges = cleanup_bridges(backend_module);
    declare_cleanup_functions(context, module, &bridges, pointer_width, &mut declarations)?;
    declare_aggregate_allocator_if_needed(
        context,
        module,
        backend_module,
        pointer_width,
        &mut declarations,
    )?;
    declare_backend_functions(context, module, backend_module, &mut declarations)?;
    Ok(declarations)
}

fn declare_external_functions(
    context: LLVMContextRef,
    module: LLVMModuleRef,
    backend_module: &BackendModule,
    declarations: &mut BTreeMap<String, FunctionDeclaration>,
) -> Result<(), BackendEmitError> {
    for external in &backend_module.externals {
        let declaration = declare_function(
            context,
            module,
            external.symbol.as_str(),
            &external.parameters,
            &external.return_value,
            false,
        )?;
        declarations.insert(external.symbol.as_str().to_owned(), declaration);
    }
    Ok(())
}

fn declare_cleanup_functions(
    context: LLVMContextRef,
    module: LLVMModuleRef,
    bridges: &[BackendCleanupBridge],
    pointer_width: u8,
    declarations: &mut BTreeMap<String, FunctionDeclaration>,
) -> Result<(), BackendEmitError> {
    for bridge in bridges {
        let symbol = cleanup_bridge_symbol(*bridge);
        if declarations.contains_key(symbol) {
            continue;
        }
        let declaration = declare_cleanup_bridge(context, module, *bridge, pointer_width)?;
        declarations.insert(symbol.to_owned(), declaration);
    }
    Ok(())
}

fn declare_aggregate_allocator_if_needed(
    context: LLVMContextRef,
    module: LLVMModuleRef,
    backend_module: &BackendModule,
    pointer_width: u8,
    declarations: &mut BTreeMap<String, FunctionDeclaration>,
) -> Result<(), BackendEmitError> {
    if !has_large_aggregate(backend_module) {
        return Ok(());
    }
    let parameters = vec![
        crate::codegen::BackendParameter {
            name: "size".to_owned(),
            role: crate::ast::Role::Erg,
            ty: BackendValueType::Integer { signed: false, width: pointer_width },
            passing: crate::codegen::BackendPassingMode::Direct,
        },
        crate::codegen::BackendParameter {
            name: "alignment".to_owned(),
            role: crate::ast::Role::Erg,
            ty: BackendValueType::Integer { signed: false, width: pointer_width },
            passing: crate::codegen::BackendPassingMode::Direct,
        },
    ];
    let return_value = crate::codegen::BackendReturn {
        role: None,
        ty: BackendValueType::Pointer,
        passing: crate::codegen::BackendReturnMode::Direct,
    };
    let declaration = declare_function(
        context,
        module,
        crate::runtime::AGGREGATE_ALLOCATE_SYMBOL,
        &parameters,
        &return_value,
        false,
    )?;
    declarations.insert(crate::runtime::AGGREGATE_ALLOCATE_SYMBOL.to_owned(), declaration);
    Ok(())
}

fn has_large_aggregate(backend_module: &BackendModule) -> bool {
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

fn declare_backend_functions(
    context: LLVMContextRef,
    module: LLVMModuleRef,
    backend_module: &BackendModule,
    declarations: &mut BTreeMap<String, FunctionDeclaration>,
) -> Result<(), BackendEmitError> {
    for function in &backend_module.functions {
        let declaration = declare_function(
            context,
            module,
            function.symbol.as_str(),
            &function.parameters,
            &function.return_value,
            function.hosted_entry_return,
        )?;
        declarations.insert(function.symbol.as_str().to_owned(), declaration);
    }
    Ok(())
}

fn cleanup_bridges(module: &BackendModule) -> Vec<BackendCleanupBridge> {
    let mut bridges = Vec::new();
    for function in &module.functions {
        // A verb that returns an owned large aggregate releases the block it
        // returns from.
        if let Some(release) = function.return_value.returned_block_release(BackendValueId(0))
            && !bridges.contains(&release.bridge)
        {
            bridges.push(release.bridge);
        }
        for block in &function.blocks {
            let operands = block.instructions.iter().flat_map(BackendInstruction::cleanup_operands);
            for operand in operands {
                if matches!(operand.bridge, BackendCleanupBridge::PerformanceDrop) {
                    continue;
                }
                if !bridges.contains(&operand.bridge) {
                    bridges.push(operand.bridge);
                }
            }
        }
    }
    bridges
}

fn cleanup_bridge_symbol(bridge: BackendCleanupBridge) -> &'static str {
    match bridge {
        BackendCleanupBridge::BufferDrop => crate::runtime::BUFFER_DROP_SYMBOL,
        BackendCleanupBridge::RegionDrop => crate::runtime::REGION_DROP_SYMBOL,
        BackendCleanupBridge::AggregateDrop { .. } => crate::runtime::AGGREGATE_DROP_SYMBOL,
        BackendCleanupBridge::BoxedDrop { .. } => crate::runtime::BOXED_DROP_SYMBOL,
        BackendCleanupBridge::SecureZero { .. } => crate::runtime::SECURE_ZERO_SYMBOL,
        BackendCleanupBridge::PerformanceDrop => "",
    }
}

fn emit_function(
    context: LLVMContextRef,
    emission: &ModuleEmission<'_>,
    function: &BackendFunction,
    declaration: FunctionDeclaration,
) -> Result<(), BackendEmitError> {
    let blocks = append_blocks(context, declaration.value, function)?;
    let builder = unsafe { LLVMCreateBuilderInContext(context) };
    if builder.is_null() {
        return Err(BackendEmitError("LLVM failed to create a builder".to_owned()));
    }
    let result = emit_blocks(context, builder, emission, function, declaration, &blocks);
    unsafe { LLVMDisposeBuilder(builder) };
    result
}

pub(super) fn block_parameters(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    function: &BackendFunction,
    blocks: &BTreeMap<BackendBlockId, LLVMBasicBlockRef>,
) -> Result<BlockParameters, BackendEmitError> {
    let mut parameters = BTreeMap::new();
    for block in &function.blocks {
        if block.id == function.entry && !block.parameters.is_empty() {
            return Err(BackendEmitError(
                "LLVM entry block parameters are not supported yet".to_owned(),
            ));
        }
        let llvm_block = blocks
            .get(&block.id)
            .copied()
            .ok_or_else(|| BackendEmitError(format!("LLVM block {} is unavailable", block.id.0)))?;
        unsafe { llvm_sys::core::LLVMPositionBuilderAtEnd(builder, llvm_block) };
        let values = block
            .parameters
            .iter()
            .map(|parameter| create_phi(context, builder, parameter))
            .collect::<Result<Vec<_>, _>>()?;
        parameters.insert(block.id, values);
    }
    Ok(parameters)
}

fn create_phi(
    context: LLVMContextRef,
    builder: LLVMBuilderRef,
    parameter: &BackendBlockParameter,
) -> Result<(BackendValueId, LLVMValueRef), BackendEmitError> {
    let ty = match parameter.ty {
        BackendValueType::Aggregate { .. } | BackendValueType::Enum { .. } => unsafe {
            LLVMPointerTypeInContext(context, 0)
        },
        _ => super::values::llvm_type(context, parameter.ty)?,
    };
    let name = CString::new(format!("block_param_{}", parameter.value.0))
        .map_err(|_| BackendEmitError("LLVM block parameter name contains NUL".to_owned()))?;
    let value = unsafe { llvm_sys::core::LLVMBuildPhi(builder, ty, name.as_ptr()) };
    if value.is_null() {
        return Err(BackendEmitError("LLVM failed to create block parameter PHI".to_owned()));
    }
    Ok((parameter.value, value))
}

fn append_blocks(
    context: LLVMContextRef,
    function: LLVMValueRef,
    backend_function: &BackendFunction,
) -> Result<BTreeMap<BackendBlockId, LLVMBasicBlockRef>, BackendEmitError> {
    let mut blocks = BTreeMap::new();
    for block in &backend_function.blocks {
        let block_name = CString::new(format!("bb{}", block.id.0))
            .map_err(|_| BackendEmitError("LLVM block name contains NUL".to_owned()))?;
        let llvm_block =
            unsafe { LLVMAppendBasicBlockInContext(context, function, block_name.as_ptr()) };
        blocks.insert(block.id, llvm_block);
    }
    Ok(blocks)
}
