use target_lexicon::PointerWidth;

use crate::ast::{Program, Role, TopLevelDecl, TypeName};
use crate::semantic::{Analysis, JudgedBodies};
use crate::target::{EntryContract, TargetSpec};

use super::bodies::{BodyUnit, is_lowered_from_mira, lower_bodies};
use super::declarations::{SharedDeclarations, build_backend_externals, scalar_external_symbols};
use super::errors::unsupported;
use super::functions::{UnitLowering, lower_shared_functions, verb_symbols};
use super::layout::ProgramLayouts;
use super::lowered_callees::LoweredCallees;
use super::runtime_externals;
use super::runtime_externals::{
    append_boxed_allocate_external, append_buffer_allocate_external, append_buffer_drop_external,
    append_console_externals, append_performance_externals, append_storage_externals,
    referenced_runtime_symbols,
};
use super::{
    BackendContractError, BackendLayoutProvider, BackendModule, BackendSymbolBindings,
    BackendValueType,
};

#[doc(hidden)]
pub fn lower_scalar_program(
    namespace: &str,
    program: &Program,
    entry_name: Option<&str>,
) -> Result<BackendModule, BackendContractError> {
    lower_program_to_backend_module(namespace, program, entry_name, None)
}

pub(crate) fn lower_program_to_backend_module(
    namespace: &str,
    program: &Program,
    entry_name: Option<&str>,
    bindings: Option<&BackendSymbolBindings>,
) -> Result<BackendModule, BackendContractError> {
    let mut standalone = program.clone();
    crate::modules::DeclarationRegistry::resolve_standalone(&mut standalone);
    let target = TargetSpec::host()
        .map_err(|error| BackendContractError::InvalidCleanupContract(error.to_string()))?;
    lower_program_to_backend_module_for_target(
        namespace,
        &standalone,
        entry_name,
        bindings,
        &target,
    )
}

/// [`lower_scalar_program`] for a program that is built for `target`.
#[doc(hidden)]
pub fn lower_scalar_program_for_target(
    namespace: &str,
    program: &Program,
    entry_name: Option<&str>,
    target: &TargetSpec,
) -> Result<BackendModule, BackendContractError> {
    let mut standalone = program.clone();
    crate::modules::DeclarationRegistry::resolve_standalone(&mut standalone);
    lower_program_to_backend_module_for_target(namespace, &standalone, entry_name, None, target)
}

pub(crate) fn lower_program_to_backend_module_for_target(
    namespace: &str,
    program: &Program,
    entry_name: Option<&str>,
    bindings: Option<&BackendSymbolBindings>,
    target: &TargetSpec,
) -> Result<BackendModule, BackendContractError> {
    lower_program_to_backend_module_for_target_with_context(
        namespace,
        program,
        entry_name,
        bindings,
        target,
        target.entry_contract(),
        &JudgedBodies::default(),
        crate::modules::aggregation::registry::STANDALONE_PACKAGE_IDENTITY,
        crate::modules::aggregation::registry::standalone_module_path(),
    )
}

pub(crate) fn lower_program_to_backend_module_for_target_with_context(
    namespace: &str,
    program: &Program,
    entry_name: Option<&str>,
    bindings: Option<&BackendSymbolBindings>,
    target: &TargetSpec,
    entry_contract: EntryContract,
    bodies: &JudgedBodies,
    package: &str,
    module_path: &str,
) -> Result<BackendModule, BackendContractError> {
    program.assert_node_identities("before lowering");
    let pointer_width = target.pointer_width;
    let layouts = ProgramLayouts::new(program, namespace, package, module_path, pointer_width);
    let analysis = analyze_after_validation(program, bodies)?;
    let semantic = &analysis.model;
    reject_floating_point_on_freestanding(program, semantic, target, entry_contract)?;
    reject_implicit_large_aggregate_allocation(semantic, &layouts, target, entry_contract)?;
    let mut module = lower_program_to_backend_module_with_layouts_and_context(
        namespace,
        program,
        entry_name,
        bindings,
        &layouts,
        bodies,
        package,
        module_path,
        pointer_width,
    )?;
    for function in &mut module.functions {
        function.hosted_entry_return = entry_contract == EntryContract::Hosted
            && entry_name == Some(function.symbol.as_str())
            && function.return_value.ty == BackendValueType::Unit;
    }
    module.validate()?;
    Ok(module)
}

fn reject_floating_point_on_freestanding(
    program: &Program,
    semantic: &crate::semantic::SemanticModel,
    target: &TargetSpec,
    entry_contract: EntryContract,
) -> Result<(), BackendContractError> {
    if entry_contract == EntryContract::Hosted {
        return Ok(());
    }
    let Some(span) = find_floating_point_span(program, semantic) else { return Ok(()) };
    Err(BackendContractError::Unsupported(super::BackendUnsupportedOperation::new(
        "floating-point lowering",
        span,
        super::BackendTargetContext {
            backend: "shared".to_owned(),
            target: target.triple().to_string(),
        },
        "floating-point values are forbidden by the freestanding target profile; use an integer or fixed-point representation",
    )))
}

fn find_floating_point_span(
    program: &Program,
    semantic: &crate::semantic::SemanticModel,
) -> Option<crate::lexer::SourceSpan> {
    let is_float = |type_name: &TypeName| {
        matches!(
            crate::ast::primitive_type(&type_name.name),
            Some(crate::ast::PrimitiveType::Float { .. })
        )
    };
    if let Some(fact) = semantic.literal_facts.iter().find(|fact| fact.kind == "float") {
        return Some(fact.span);
    }
    program.declarations.iter().find_map(|declaration| {
        let type_name = match declaration {
            TopLevelDecl::Verb(verb) => verb
                .params
                .iter()
                .map(|parameter| &parameter.ty)
                .chain(verb.return_type.iter().map(|return_type| &return_type.ty))
                .find(|type_name| is_float(type_name)),
            TopLevelDecl::ExternalVerb(verb) => verb
                .params
                .iter()
                .map(|parameter| &parameter.ty)
                .chain(verb.return_type.iter().map(|return_type| &return_type.ty))
                .find(|type_name| is_float(type_name)),
            TopLevelDecl::Struct(definition) => definition
                .fields
                .iter()
                .map(|field| &field.ty)
                .find(|type_name| is_float(type_name)),
            TopLevelDecl::Enum(definition) => {
                definition.variants.iter().find_map(|variant| match &variant.payload {
                    crate::ast::EnumPayload::Tuple(types) => types.iter().find(|ty| is_float(ty)),
                    crate::ast::EnumPayload::Struct(fields) => {
                        fields.iter().map(|field| &field.ty).find(|ty| is_float(ty))
                    }
                    crate::ast::EnumPayload::Unit => None,
                })
            }
            _ => None,
        };
        type_name.map(|type_name| type_name.span)
    })
}

fn reject_implicit_large_aggregate_allocation(
    semantic: &crate::semantic::SemanticModel,
    layouts: &ProgramLayouts<'_>,
    target: &TargetSpec,
    entry_contract: EntryContract,
) -> Result<(), BackendContractError> {
    if entry_contract == EntryContract::Hosted {
        return Ok(());
    }
    for (binding_index, type_name) in &semantic.binding_type_names {
        // A view observes or borrows a value that another participant holds; only an owner's
        // value would need the storage.
        let binding = semantic.bindings.get(*binding_index);
        if binding.is_some_and(|binding| matches!(binding.role, Role::Abs | Role::Ins)) {
            continue;
        }
        let Some(layout) = layouts.layout_for(type_name) else { continue };
        if layout.size < super::LARGE_AGGREGATE_THRESHOLD {
            continue;
        }
        let span = binding.map_or(type_name.span, |binding| binding.span);
        return Err(BackendContractError::Unsupported(super::BackendUnsupportedOperation::new(
            "large aggregate implicit allocation",
            span,
            super::BackendTargetContext {
                backend: "shared".to_owned(),
                target: target.triple().to_string(),
            },
            format!(
                "aggregate layout size {} exceeds target stack limit, and implicit dynamic allocation is forbidden on freestanding targets",
                layout.size
            ),
        )));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn lower_program_to_backend_module_with_layouts(
    namespace: &str,
    program: &Program,
    entry_name: Option<&str>,
    bindings: Option<&BackendSymbolBindings>,
    layouts: &impl BackendLayoutProvider,
) -> Result<BackendModule, BackendContractError> {
    let mut standalone = program.clone();
    crate::modules::DeclarationRegistry::resolve_standalone(&mut standalone);
    lower_program_to_backend_module_with_layouts_and_context(
        namespace,
        &standalone,
        entry_name,
        bindings,
        layouts,
        &JudgedBodies::default(),
        crate::modules::aggregation::registry::STANDALONE_PACKAGE_IDENTITY,
        crate::modules::aggregation::registry::standalone_module_path(),
        PointerWidth::U64,
    )
}

pub(crate) fn lower_program_to_backend_module_with_layouts_and_context(
    namespace: &str,
    program: &Program,
    entry_name: Option<&str>,
    bindings: Option<&BackendSymbolBindings>,
    layouts: &impl BackendLayoutProvider,
    bodies: &JudgedBodies,
    package: &str,
    module_path: &str,
    pointer_width: PointerWidth,
) -> Result<BackendModule, BackendContractError> {
    let program_layouts =
        ProgramLayouts::new(program, namespace, package, module_path, pointer_width);
    let analysis = analyze_after_validation(program, bodies)?;
    let declarations = SharedDeclarations::new(namespace, &analysis.program, &program_layouts)?;
    let externals = declarations.externals.iter().map(|(external, _)| *external);
    let external_symbols =
        scalar_external_symbols(namespace, &externals.collect::<Vec<_>>(), bindings)?;
    let verb_symbols = verb_symbols(namespace, &declarations, entry_name)?;
    let callees = LoweredCallees::of_declarations(
        &declarations,
        &verb_symbols,
        &external_symbols,
        &program_layouts,
    );
    let functions = if is_lowered_from_mira() {
        let unit = BodyUnit { namespace, layouts, callees: &callees };
        lower_bodies(&unit, &analysis, &declarations, verb_symbols)?
    } else {
        let semantic = &analysis.model;
        let plans = super::lower_semantic_cleanup_with_provider(semantic, &program_layouts)?;
        let schedule = super::exits::CleanupSchedule::build(semantic, &program_layouts)?;
        let unit = UnitLowering {
            layouts,
            callees: &callees,
            dispatch: &declarations.dynamic,
            cleanup: (&plans, &schedule),
        };
        let judged = (&analysis.program, &analysis.resolutions);
        lower_shared_functions(&unit, judged, &declarations, verb_symbols)?
    };
    let mut module = BackendModule {
        externals: build_backend_externals(declarations.externals, external_symbols)?,
        functions,
        runtime_checks: crate::codegen::RuntimeCheckReporting::Trap,
    };
    append_performance_externals(&mut module.externals, &declarations.performance_externals)?;
    append_runtime_externals(&mut module, &program_layouts)?;
    remove_defined_function_externals(&mut module);
    module.validate()?;
    Ok(module)
}

/// Declares the functions of the runtime that the functions of `module` call.
fn append_runtime_externals(
    module: &mut BackendModule,
    layouts: &ProgramLayouts<'_>,
) -> Result<(), BackendContractError> {
    let mut runtime_symbols = referenced_runtime_symbols(&module.functions);
    if module
        .externals
        .iter()
        .any(|external| external.symbol.as_str() == crate::runtime::REGION_OPEN_SYMBOL)
    {
        runtime_symbols.insert(crate::runtime::BUFFER_DROP_SYMBOL.to_owned());
    }
    append_buffer_drop_external(&mut module.externals, &runtime_symbols)?;
    append_buffer_allocate_external(&mut module.externals, &runtime_symbols)?;
    append_boxed_allocate_external(&mut module.externals, &runtime_symbols, layouts)?;
    append_storage_externals(&mut module.externals, &runtime_symbols, layouts)?;
    runtime_externals::append_buffer_runtime_externals(&mut module.externals, &runtime_symbols)?;
    append_console_externals(&mut module.externals, &runtime_symbols)
}

/// REQ-CG-0053, REQ-OWN-0112: the program that is lowered is the one the analysis judged, which
/// holds the `drop` statements of the short form of a conditional (ADR-0153). REQ-CG-0114: its
/// bodies and those of its instances are built in MIRA.
fn analyze_after_validation(
    program: &Program,
    bodies: &JudgedBodies,
) -> Result<Analysis, BackendContractError> {
    let analysis = crate::semantic::analyze_accepted(program, bodies).map_err(|error| {
        let diagnostic = crate::diagnostics::semantic_diagnostic(&error);
        unsupported(
            crate::lexer::SourceSpan::new(0, 0),
            format!(
                "internal compiler error: semantic validation invariant violated: {} {}",
                diagnostic.code(),
                diagnostic.message()
            ),
        )
    })?;
    crate::mira::assert_bodies_hold(&analysis);
    Ok(analysis)
}

fn remove_defined_function_externals(module: &mut BackendModule) {
    module.externals.retain(|external| {
        !module
            .functions
            .iter()
            .any(|function| function.symbol.as_str() == external.symbol.as_str())
    });
}
