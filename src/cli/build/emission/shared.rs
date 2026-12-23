use crate::codegen::{BackendEmitError, BackendModule, BackendSymbolBindings};
use crate::configuration::CompilerConfiguration;
use crate::modules::ModuleObjectPlan;

pub(super) fn retain_reachable_root_functions(
    module: &mut crate::codegen::BackendModule,
    entry_symbol: &str,
    required_symbols: &std::collections::BTreeSet<String>,
) {
    let mut roots = std::collections::BTreeSet::from([entry_symbol.to_owned()]);
    roots.extend(required_symbols.iter().cloned());
    retain_reachable_functions(module, &roots);
}

fn retain_reachable_functions(
    module: &mut crate::codegen::BackendModule,
    roots: &std::collections::BTreeSet<String>,
) {
    let functions = module
        .functions
        .iter()
        .map(|function| (function.symbol.as_str().to_owned(), function))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut reachable = std::collections::BTreeSet::new();
    let mut pending = roots.iter().cloned().collect::<std::collections::VecDeque<_>>();
    while let Some(symbol) = pending.pop_front() {
        if !reachable.insert(symbol.clone()) {
            continue;
        }
        let Some(function) = functions.get(&symbol) else { continue };
        for block in &function.blocks {
            for instruction in &block.instructions {
                // A call, a function in a vtable, or a cleanup that runs a
                // `Drop` performance.
                for callee in instruction.referenced_functions() {
                    if functions.contains_key(callee.as_str()) {
                        pending.push_back(callee.as_str().to_owned());
                    }
                }
            }
        }
    }
    module.functions.retain(|function| reachable.contains(function.symbol.as_str()));
}

/// The whole program as one backend module (ADR-0113).
pub(super) struct LinkedProgram {
    pub(super) module: BackendModule,
    /// Functions emitted with local linkage: every function but the entry.
    pub(super) local_symbols: std::collections::BTreeSet<String>,
}

/// A semantic error met while emitting, after the plan was validated, as
/// `error[E####]: message` and never as Debug output.
fn semantic_failure(error: crate::semantic::SemanticError) -> BackendEmitError {
    BackendEmitError(format!(
        "semantic analysis failed: {}",
        crate::diagnostics::render_unlocated_semantic_error(&error)
    ))
}

/// The units of a plan that are built.
pub(super) struct BuiltUnits {
    pub(super) object_plan: ModuleObjectPlan,
    /// The instances of the generic verbs of the units.
    pub(super) instances: Vec<crate::semantic::GenericInstance>,
    /// What the calls of each unit mean, in the order of the units.
    decisions: Vec<crate::semantic::ReceiverDecisions>,
    /// What the generic verbs of each unit write, in the order of the units.
    written_verbs: Vec<Vec<crate::semantic::WrittenVerb>>,
}

/// The units of `plan` that are built, each analysed as the program that its module writes.
pub(super) fn built_units(
    plan: &crate::modules::ModuleCompilationPlan,
    configuration: &CompilerConfiguration,
) -> Result<BuiltUnits, BackendEmitError> {
    let object_plan = plan.object_plan().map_err(|error| {
        BackendEmitError(format!(
            "module object planning failed: {}",
            crate::diagnostics::render_unlocated_diagnostic(
                &crate::diagnostics::module_diagnostic(&error)
            )
        ))
    })?;
    let mut recorded = Vec::new();
    let (mut decisions, mut written_verbs) = (Vec::new(), Vec::new());
    let mut combined_program =
        crate::ast::Program { file_metadata: Vec::new(), declarations: Vec::new() };
    for unit in object_plan.units() {
        let targeted = crate::semantic::filter_program_for_target_checked(
            unit.program(),
            configuration.target(),
        )
        .map_err(semantic_failure)?;
        let expansion_program = crate::codegen::normalize_program(&targeted);
        let model =
            crate::semantic::analyze_resolved(&expansion_program).map_err(semantic_failure)?.model;
        decisions.push(crate::semantic::ReceiverDecisions::of(&model));
        written_verbs.push(model.written_verbs);
        recorded.extend(model.generic_instances);
        combined_program.declarations.extend(expansion_program.declarations);
    }
    let instances = crate::codegen::expand_generic_instances(&combined_program, &recorded)?;
    Ok(BuiltUnits { object_plan, instances, decisions, written_verbs })
}

pub(super) fn lower_program(
    units: &BuiltUnits,
    symbol: &str,
    configuration: &CompilerConfiguration,
    bindings: &BackendSymbolBindings,
    backend: &str,
    check_locations: Option<&crate::session::SharedSourceMap>,
) -> Result<LinkedProgram, BackendEmitError> {
    let context = SharedLoweringContext { symbol, configuration, bindings, units, backend };
    let mut modules = (0..units.object_plan.units().len())
        .map(|index| lower_unit_module(index, &context))
        .collect::<Result<Vec<_>, _>>()?;
    let required_symbols = required_performance_symbols(&modules);
    if let Some(root) = modules.first_mut() {
        retain_reachable_root_functions(root, symbol, &required_symbols);
    }
    let root_calls = modules.first().map(called_symbols).unwrap_or_default();
    let reachable_modules = reachable_module_symbols(&modules, &root_calls);
    for (module, reachable) in modules.iter_mut().skip(1).zip(reachable_modules) {
        module.functions.retain(|function| reachable.contains(function.symbol.as_str()));
    }
    for module in &mut modules {
        retain_referenced_externals(module);
    }
    let mut program = super::linkage::link_program(modules, symbol)?;
    if let Some(source_map) = check_locations {
        program.module.runtime_checks =
            super::checks::runtime_check_reporting(&program.module, source_map);
    }
    Ok(program)
}

struct SharedLoweringContext<'a> {
    symbol: &'a str,
    configuration: &'a CompilerConfiguration,
    bindings: &'a BackendSymbolBindings,
    units: &'a BuiltUnits,
    backend: &'a str,
}

fn lower_unit_module(
    index: usize,
    context: &SharedLoweringContext<'_>,
) -> Result<BackendModule, BackendEmitError> {
    let object_plan = &context.units.object_plan;
    let unit = &object_plan.units()[index];
    let targeted_program = crate::semantic::filter_program_for_target_checked(
        unit.program(),
        context.configuration.target(),
    )
    .map_err(semantic_failure)?;
    crate::semantic::validate_stack_limit_backend_target(
        &targeted_program,
        context.configuration.target(),
        context.backend,
    )
    .map_err(semantic_failure)?;
    let targeted = crate::codegen::normalize_program(&targeted_program);
    let units = context.units;
    let written = &units.written_verbs[index];
    let program = crate::codegen::specialize_program(&targeted, &units.instances, written)?;
    lower_unit_backend_module(index, &object_plan.with_every_type(&program), context)
}

fn lower_unit_backend_module(
    index: usize,
    program: &crate::ast::Program,
    context: &SharedLoweringContext<'_>,
) -> Result<crate::codegen::BackendModule, BackendEmitError> {
    let object_plan = &context.units.object_plan;
    let unit = &object_plan.units()[index];
    crate::codegen::lower_program_to_backend_module_for_target_with_context(
        unit.namespace().symbol_prefix(),
        program,
        (index == 0).then_some(context.symbol),
        Some(context.bindings),
        context.configuration.target(),
        context.configuration.entry_contract(),
        &context.units.decisions[index],
        object_plan.package_identity(),
        unit.namespace().module_path(),
    )
    .map_err(|error| {
        let error = error.with_backend_context(
            context.backend,
            context.configuration.target().triple().to_string(),
        );
        let location = if index == 0 {
            "root semantic lowering".to_owned()
        } else {
            format!("module `{}` semantic lowering", unit.namespace().module_path())
        };
        BackendEmitError(format!("{} {} failed: {error}", context.backend, location))
    })
}

fn required_performance_symbols(modules: &[BackendModule]) -> std::collections::BTreeSet<String> {
    modules
        .iter()
        .skip(1)
        .flat_map(|module| module.functions.iter())
        .flat_map(|function| function.blocks.iter())
        .flat_map(|block| block.instructions.iter())
        .flat_map(|instruction| instruction.referenced_functions())
        .filter(|callee| callee.kind() == crate::codegen::SymbolKind::Performance)
        .map(|callee| callee.as_str().to_owned())
        .collect()
}

fn called_symbols(module: &crate::codegen::BackendModule) -> std::collections::BTreeSet<String> {
    module.functions.iter().flat_map(called_symbols_in_function).collect()
}

fn reachable_module_symbols(
    modules: &[BackendModule],
    roots: &std::collections::BTreeSet<String>,
) -> Vec<std::collections::BTreeSet<String>> {
    let calls = modules
        .iter()
        .flat_map(|module| module.functions.iter())
        .map(|function| (function.symbol.as_str().to_owned(), called_symbols_in_function(function)))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut reachable = std::collections::BTreeSet::new();
    let mut pending = roots.iter().cloned().collect::<std::collections::VecDeque<_>>();
    while let Some(symbol) = pending.pop_front() {
        if !reachable.insert(symbol.clone()) {
            continue;
        }
        if let Some(callees) = calls.get(&symbol) {
            pending.extend(callees.iter().cloned());
        }
    }
    modules
        .iter()
        .skip(1)
        .map(|module| {
            module
                .functions
                .iter()
                .map(|function| function.symbol.as_str().to_owned())
                .filter(|symbol| reachable.contains(symbol))
                .collect()
        })
        .collect()
}

fn called_symbols_in_function(
    function: &crate::codegen::BackendFunction,
) -> std::collections::BTreeSet<String> {
    function
        .blocks
        .iter()
        .flat_map(|block| block.instructions.iter())
        .flat_map(|instruction| instruction.referenced_functions())
        .map(|callee| callee.as_str().to_owned())
        .collect()
}

fn retain_referenced_externals(module: &mut crate::codegen::BackendModule) {
    let mut referenced = module
        .functions
        .iter()
        .flat_map(|function| function.blocks.iter())
        .flat_map(|block| block.instructions.iter())
        .flat_map(|instruction| instruction.referenced_functions())
        .map(|callee| callee.as_str().to_owned())
        .collect::<std::collections::BTreeSet<_>>();
    if referenced.contains(crate::runtime::REGION_OPEN_SYMBOL)
        || module.functions.iter().any(|function| {
            function.parameters.iter().any(|parameter| {
                parameter.ty == crate::codegen::BackendValueType::Pointer
                    && matches!(
                        parameter.passing,
                        crate::codegen::BackendPassingMode::OwnershipTransfer { .. }
                    )
            })
        })
    {
        referenced.insert(crate::runtime::BUFFER_DROP_SYMBOL.to_owned());
    }
    module.externals.retain(|external| referenced.contains(external.symbol.as_str()));
}
