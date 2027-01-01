use std::collections::BTreeMap;

use crate::ast::{Program, TopLevelDecl, TypeName};
use crate::semantic::{JudgedBodies, SemanticModel};
use crate::target::TargetSpec;

use super::super::collision::{ExternalContract, external_contract};
use super::super::objects::ModuleObjectOwner;
use super::super::registry::ROOT_MODULE_PATH;
use super::super::types::ModuleError;
use super::super::unit::ModuleUnit;
use super::super::validation::{
    declarations_are_identical_without_spans, export_identity, target_scopes_are_disjoint,
    target_selector,
};

/// One program of a compilation plan that the semantic analysis accepted,
/// with what the analysis recorded about it.
#[derive(Debug)]
pub(crate) struct AnalyzedProgram {
    /// The program as the plan holds it, before target filtering.
    pub(crate) written: Program,
    /// The program after target filtering and before normalization.
    pub(crate) targeted: Program,
    pub(crate) model: SemanticModel,
    /// What the calls of each body name (REQ-CG-0096).
    pub(crate) bodies: JudgedBodies,
    /// The package and the module path of the program, as an importer writes it; the module path of
    /// the caller is that of the root module.
    pub(crate) package: String,
    pub(crate) module_path: String,
}

/// The programs of a compilation plan that validated: the caller, then each
/// imported unit, each with its semantic model.
#[derive(Debug)]
pub(crate) struct AnalyzedPlan {
    pub(crate) programs: Vec<AnalyzedProgram>,
}

/// Validates source programs after target filtering and normalization, including
/// generated serialization verbs, but before generic specialization. The
/// caller, object units, and imported units with the types of every unit
/// are checked here; later semantic failures are compiler invariants.
///
/// `backend` is the name of the selected native backend: whether a
/// `meta stack_limit` contract can be proved depends on it and on `target`
/// alone, so a program that cannot be built is rejected here, by `actus check`
/// as well as by `actus build`.
pub(crate) fn validate_compilation_plan(
    plan: &super::compilation::ModuleCompilationPlan,
    target: &TargetSpec,
    backend: &str,
) -> Result<(), ModuleError> {
    analyze_compilation_plan(plan, target, backend).map(|_| ())
}

/// Judges the program that `plan` compiles alone, as [`analyze_compilation_plan`] does first:
/// with its constants and with the verbs of its serialization contracts, and without the units
/// that it imports.
/// REQ-MOD-0032
pub(crate) fn validate_plan_caller(
    plan: &super::compilation::ModuleCompilationPlan,
    target: &TargetSpec,
) -> Result<(), ModuleError> {
    analyze_plan_caller(plan, target).map(|_| ())
}

fn analyze_plan_caller(
    plan: &super::compilation::ModuleCompilationPlan,
    target: &TargetSpec,
) -> Result<AnalyzedProgram, ModuleError> {
    let targeted = filter_program(plan.caller(), target)?;
    let (model, bodies) = validate_program(&targeted)?;
    let (package, module_path) = (plan.package_identity().to_owned(), ROOT_MODULE_PATH.to_owned());
    let written = plan.caller().clone();
    Ok(AnalyzedProgram { written, targeted, model, bodies, package, module_path })
}

/// Validates `plan` exactly as [`validate_compilation_plan`] does and keeps the
/// semantic models of what it analyzed: the caller (which is also the root
/// unit of the object plan) and every imported unit, each on its own. The
/// analyses of an imported unit with the types of every unit only
/// validate and are not kept: they repeat the unit with extra declarations.
pub(crate) fn analyze_compilation_plan(
    plan: &super::compilation::ModuleCompilationPlan,
    target: &TargetSpec,
    backend: &str,
) -> Result<AnalyzedPlan, ModuleError> {
    let mut programs = vec![analyze_plan_caller(plan, target)?];
    let object_plan = plan.object_plan()?;
    for unit in object_plan.units() {
        let targeted = filter_program(unit.program(), target)?;
        let (model, bodies) = validate_program(&targeted)?;
        let ModuleObjectOwner::Imported { module_path } = unit.owner() else { continue };
        super::super::scope::check_role_dispatches(
            &plan.role_dispatch_candidates,
            module_path,
            (&targeted, &bodies),
        )?;
        let (written, module_path) = (unit.program().clone(), module_path.clone());
        let package = plan.package_of(&module_path).to_owned();
        let program = AnalyzedProgram { written, targeted, model, bodies, package, module_path };
        programs.push(program);
    }
    validate_whole_program(&programs)?;
    for AnalyzedProgram { targeted, bodies, .. } in &programs[1..] {
        let complete = object_plan.with_every_type(targeted);
        crate::semantic::analyze_again(&crate::codegen::normalize_program(&complete), bodies)
            .map_err(|error| ModuleError::Semantic(Box::new(error)))?;
    }
    validate_stack_limit_proof(&programs, target, backend)?;
    Ok(AnalyzedPlan { programs })
}

/// A missing proof is the last thing that is reported about `meta stack_limit`: an error of the
/// program itself, such as a recursive path through another module, is found on every target.
/// REQ-EFF-0012
fn validate_stack_limit_proof(
    programs: &[AnalyzedProgram],
    target: &TargetSpec,
    backend: &str,
) -> Result<(), ModuleError> {
    programs.iter().try_for_each(|program| {
        let targeted = &program.targeted;
        crate::semantic::validate_stack_limit_backend_target(targeted, target, backend)
            .map_err(|error| ModuleError::Semantic(Box::new(error)))
    })
}

/// ADR-0149: the checks that read every unit of the plan together.
/// REQ-TYPE-0038, REQ-CLEAN-0086, REQ-STD-0021
fn validate_whole_program(programs: &[AnalyzedProgram]) -> Result<(), ModuleError> {
    let models = || programs.iter().map(|program| &program.model);
    let facts = || models().map(|model| &model.unit_facts);
    crate::semantic::check_program(facts())
        .and_then(|()| crate::semantic::reject_zeroed_instances(models()))
        .map_err(|error| ModuleError::Semantic(Box::new(error)))
}

fn filter_program(program: &Program, target: &TargetSpec) -> Result<Program, ModuleError> {
    crate::semantic::filter_program_for_target_checked(program, target)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))
}

/// The plan already annotated `program` (ADR-0108); normalization preserves
/// the annotation, so validation analyzes it without resolving again. What its bodies name is given
/// with the model, for the next judgement of the same bodies. Each body is built in MIRA.
/// REQ-CG-0096, REQ-CG-0114
fn validate_program(program: &Program) -> Result<(SemanticModel, JudgedBodies), ModuleError> {
    let normalized = crate::codegen::normalize_program(program);
    let analysis = crate::semantic::analyze_resolved(&normalized)
        .map_err(|error| ModuleError::Semantic(Box::new(error)))?;
    crate::mira::assert_bodies_hold(&analysis);
    let bodies = analysis.judged_bodies(&normalized);
    Ok((analysis.model, bodies))
}

/// Rejects a declaration name that two modules of the plan declare.
///
/// REQ-MOD-0008, REQ-MOD-0010, REQ-MOD-0011: verbs, constants, structs, enums and packs written
/// in Actus never collide. Two verbs of one name in two modules are two declarations with two
/// native symbols, two constants are two constants, and two types are two types; a use names the
/// one it resolves to (BUG-0187). REQ-MOD-0009: a C symbol has one meaning, so two `extern "C"`
/// declarations of it are one declaration only with an equal contract. REQ-MOD-0013: roles
/// never collide either.
pub(super) fn validate_symbol_collisions(
    local_declarations: &[TopLevelDecl],
    units: &[ModuleUnit],
) -> Result<(), ModuleError> {
    let mut symbols = BTreeMap::new();
    record_symbols(ROOT_MODULE_PATH, local_declarations, &mut symbols)?;
    for unit in units {
        record_symbols(
            unit.identity().module_path(),
            &unit.implementation().declarations,
            &mut symbols,
        )?;
    }
    Ok(())
}

fn record_symbols(
    module: &str,
    declarations: &[TopLevelDecl],
    symbols: &mut BTreeMap<(String, String), Vec<SymbolRecord>>,
) -> Result<(), ModuleError> {
    for declaration in declarations {
        let Some((kind, name)) = export_identity(declaration) else { continue };
        if matches!(kind, "verb" | "const" | "struct" | "enum" | "pack" | "role")
            && external_contract(declaration).is_none()
        {
            continue;
        }
        if kind == "perform" && performs_own_declaration(declaration, declarations) {
            continue;
        }
        let key = (kind.to_owned(), name.clone());
        let record = SymbolRecord {
            module: module.to_owned(),
            external_contract: external_contract(declaration),
            declaration: declaration.clone(),
        };
        let records = symbols.entry(key).or_default();
        for first in records.iter() {
            if first.module == module
                || target_scopes_are_disjoint(
                    target_selector(&first.declaration),
                    target_selector(&record.declaration),
                )
            {
                continue;
            }
            if declarations_are_identical_without_spans(&first.declaration, declaration) {
                continue;
            }
            if first.external_contract.is_some()
                && first.external_contract == record.external_contract
            {
                continue;
            }
            return Err(ModuleError::SymbolCollision {
                symbol: if record.external_contract.is_some() {
                    format!("native symbol `{name}`")
                } else {
                    format!("{kind} `{name}`")
                },
                first_module: first.module.clone(),
                second_module: module.to_owned(),
            });
        }
        records.push(record);
    }
    Ok(())
}

/// REQ-MOD-0013: a performance whose role or target type, or a type argument of that, is declared
/// by its own module is a performance of that declaration, whatever another module's performance
/// of a type or a role of the same name is: the two name two declarations.
fn performs_own_declaration(declaration: &TopLevelDecl, declarations: &[TopLevelDecl]) -> bool {
    let TopLevelDecl::Perform(perform) = declaration else { return false };
    declarations.iter().any(|declared| match declared {
        TopLevelDecl::Struct(value) => names(&perform.target, &value.name),
        TopLevelDecl::Enum(value) => names(&perform.target, &value.name),
        TopLevelDecl::Pack(value) => names(&perform.target, &value.name),
        TopLevelDecl::Role(value) => {
            value.name == perform.role_name || names(&perform.target, &value.name)
        }
        _ => false,
    })
}

/// Whether `type_name`, or a type argument of it at any depth, is written `name`.
fn names(type_name: &TypeName, name: &str) -> bool {
    type_name.name == name || type_name.arguments.iter().any(|argument| names(argument, name))
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SymbolRecord {
    module: String,
    external_contract: Option<ExternalContract>,
    declaration: TopLevelDecl,
}
