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
use super::declarations::{FunctionDeclaration, apply_freestanding_attributes, declare_function};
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
    let entry_contract = target.map_or(EntryContract::Hosted, TargetSpec::entry_contract);
    if let Some(target) = target {
        super::object::set_target(owned_module.raw, target)?;
    }
    let declarations = declare_module_functions(context.raw, owned_module.raw, module)?;
    if entry_contract == EntryContract::Freestanding {
        for declaration in declarations.values() {
            apply_freestanding_attributes(context.raw, declaration.value)?;
        }
    }
    let emission =
        ModuleEmission { declarations: &declarations, runtime_checks: &module.runtime_checks };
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
) -> Result<BTreeMap<String, FunctionDeclaration>, BackendEmitError> {
    let mut declarations = BTreeMap::new();
    declare_external_functions(context, module, backend_module, &mut declarations)?;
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
