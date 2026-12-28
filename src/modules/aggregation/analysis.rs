use std::collections::HashMap;
use std::path::PathBuf;

use crate::ast::{ExternalVerbDecl, ForeignAbi, Program, TopLevelDecl};
use crate::semantic::{
    Analysis, SemanticModel, analyze, analyze_program, analyze_resolved,
    filter_program_for_target_checked, validate_bounded_recursion,
    validate_stack_limit_dynamic_dispatch, validate_stack_limit_native_claims,
    validate_stack_limit_recursion,
};

use super::super::resolver::ModuleResolver;
use super::plan::{build_compilation_plan, build_module_compilation_plan_with_overlays};
use super::types::ModuleError;
use super::unit::{ModuleUnit, load_module_unit};

pub fn analyze_module(
    resolver: &ModuleResolver,
    module_path: &str,
) -> Result<SemanticModel, ModuleError> {
    let unit = load_module_unit(resolver, module_path)?;
    analyze_module_unit(&unit)
}

/// [`analyze_module`], returning the program that was judged and the records
/// of its nodes together with the model (REQ-CG-0053).
pub fn analyze_module_program(
    resolver: &ModuleResolver,
    module_path: &str,
) -> Result<Analysis, ModuleError> {
    let unit = load_module_unit(resolver, module_path)?;
    analyze_program(unit.implementation()).map_err(|error| ModuleError::Semantic(Box::new(error)))
}

pub fn analyze_module_unit(unit: &ModuleUnit) -> Result<SemanticModel, ModuleError> {
    analyze(unit.implementation()).map_err(|error| ModuleError::Semantic(Box::new(error)))
}

pub fn analyze_module_with_overlays(
    resolver: &ModuleResolver,
    module_path: &str,
    overlays: &HashMap<PathBuf, String>,
) -> Result<SemanticModel, ModuleError> {
    // The loaded unit binds imports of its own modules (ADR-0110).
    let unit = super::unit::load_module_unit_with_overlays(resolver, module_path, overlays)?;
    let program = resolve_module_imports_with_overlays(
        unit.implementation(),
        resolver,
        overlays,
        module_path,
    )?;
    analyze_resolved(&program)
        .map(|analysis| analysis.model)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))
}

pub fn analyze_module_with_overlays_for_target(
    resolver: &ModuleResolver,
    module_path: &str,
    overlays: &HashMap<PathBuf, String>,
    target: &crate::target::TargetSpec,
) -> Result<SemanticModel, ModuleError> {
    // The loaded unit binds imports of its own modules (ADR-0110).
    let unit = super::unit::load_module_unit_with_overlays(resolver, module_path, overlays)?;
    let program = resolve_module_imports_with_overlays(
        unit.implementation(),
        resolver,
        overlays,
        module_path,
    )?;
    let program = filter_program_for_target_checked(&program, target)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))?;
    analyze_resolved(&program)
        .map(|analysis| analysis.model)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))
}

pub fn analyze_with_imports(
    program: &Program,
    resolver: &ModuleResolver,
) -> Result<SemanticModel, ModuleError> {
    analyze_program_with_imports(program, resolver).map(Analysis::into_model)
}

/// [`analyze_with_imports`], returning the program that was judged, which
/// holds what it imports, and the records of its nodes together with the
/// model (REQ-CG-0053).
pub fn analyze_program_with_imports(
    program: &Program,
    resolver: &ModuleResolver,
) -> Result<Analysis, ModuleError> {
    let plan = build_compilation_plan(program, resolver)?;
    analyze_imported_units(&plan, resolver, &HashMap::new())?;
    let expanded = plan.caller().clone();
    analyze_resolved(&expanded).map_err(|error| ModuleError::Semantic(Box::new(error)))
}

pub fn analyze_with_imports_for_target(
    program: &Program,
    resolver: &ModuleResolver,
    target: &crate::target::TargetSpec,
) -> Result<SemanticModel, ModuleError> {
    let plan = build_compilation_plan(program, resolver)?;
    analyze_imported_units_for_target(&plan, resolver, &HashMap::new(), target)?;
    let expanded = plan.caller().clone();
    let filtered = filter_program_for_target_checked(&expanded, target)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))?;
    analyze_resolved(&filtered)
        .map(|analysis| analysis.model)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))
}

pub fn analyze_with_imports_with_overlays_for_target(
    program: &Program,
    resolver: &ModuleResolver,
    overlays: &HashMap<PathBuf, String>,
    target: &crate::target::TargetSpec,
) -> Result<SemanticModel, ModuleError> {
    let plan = super::plan::build_compilation_plan_with_overlays(program, resolver, overlays)?;
    analyze_imported_units_for_target(&plan, resolver, overlays, target)?;
    let expanded = plan.caller().clone();
    let filtered = filter_program_for_target_checked(&expanded, target)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))?;
    analyze_resolved(&filtered)
        .map(|analysis| analysis.model)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))
}

fn analyze_imported_units(
    plan: &super::plan::ModuleCompilationPlan,
    resolver: &ModuleResolver,
    overlays: &HashMap<PathBuf, String>,
) -> Result<(), ModuleError> {
    for unit in plan.units() {
        // The unit's implementation with its own-module imports bound
        // (ADR-0110); re-parsing would load the unit as its own dependency.
        let program = unit.implementation();
        let module_plan = build_module_compilation_plan_with_overlays(
            unit.identity().module_path(),
            program,
            resolver,
            overlays,
        )?;
        validate_bounded_recursion(module_plan.caller())
            .map_err(|error| ModuleError::Semantic(Box::new(error)))?;
        validate_stack_limit_contracts(module_plan.caller())?;
        let expanded = module_scope_program(module_plan.caller());
        analyze_resolved(&expanded).map_err(|error| ModuleError::Semantic(Box::new(error)))?;
    }
    Ok(())
}

fn analyze_imported_units_for_target(
    plan: &super::plan::ModuleCompilationPlan,
    resolver: &ModuleResolver,
    overlays: &HashMap<PathBuf, String>,
    target: &crate::target::TargetSpec,
) -> Result<(), ModuleError> {
    for unit in plan.units() {
        // The unit's implementation with its own-module imports bound
        // (ADR-0110); re-parsing would load the unit as its own dependency.
        let program = unit.implementation();
        let module_plan = build_module_compilation_plan_with_overlays(
            unit.identity().module_path(),
            program,
            resolver,
            overlays,
        )?;
        let targeted = filter_program_for_target_checked(module_plan.caller(), target)
            .map_err(|error| ModuleError::Semantic(Box::new(error)))?;
        validate_bounded_recursion(&targeted)
            .map_err(|error| ModuleError::Semantic(Box::new(error)))?;
        validate_stack_limit_contracts(&targeted)?;
        let expanded = module_scope_program(&targeted);
        analyze_resolved(&expanded).map_err(|error| ModuleError::Semantic(Box::new(error)))?;
    }
    Ok(())
}

fn validate_stack_limit_contracts(program: &Program) -> Result<(), ModuleError> {
    validate_stack_limit_recursion(program)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))?;
    validate_stack_limit_native_claims(program)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))?;
    validate_stack_limit_dynamic_dispatch(program)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))?;
    Ok(())
}

fn module_scope_program(program: &Program) -> Program {
    let declarations = program
        .declarations
        .iter()
        .map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) => TopLevelDecl::ExternalVerb(ExternalVerbDecl {
                is_open: verb.is_open,
                doc: verb.doc.clone(),
                contract: verb.contract.clone(),
                unsafe_boundary: false,
                module_import: true,
                abi: Some(ForeignAbi::C),
                metadata: verb.metadata.clone(),
                name: verb.name.clone(),
                native_symbol: None,
                provider_namespace: None,
                generic_parameters: verb.generic_parameters.clone(),
                params: verb.params.clone(),
                return_type: verb.return_type.clone(),
                span: verb.span,
                identity: verb.identity,
                instance: verb.instance.clone(),
            }),
            _ => declaration.clone(),
        })
        .collect();
    Program { file_metadata: program.file_metadata.clone(), declarations }
}

pub fn resolve_imports(
    program: &Program,
    resolver: &ModuleResolver,
) -> Result<Program, ModuleError> {
    Ok(build_compilation_plan(program, resolver)?.caller().clone())
}

fn resolve_module_imports_with_overlays(
    program: &Program,
    resolver: &ModuleResolver,
    overlays: &HashMap<PathBuf, String>,
    module_path: &str,
) -> Result<Program, ModuleError> {
    Ok(build_module_compilation_plan_with_overlays(module_path, program, resolver, overlays)?
        .caller()
        .clone())
}
