use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::ast::{Program, TopLevelDecl};

use super::super::super::resolver::ModuleResolver;
use super::super::declarations::{append_internal_declarations, append_public_declarations};
use super::super::objects::{ModuleObjectPlan, build_object_plan};
use super::super::registry::DeclarationRegistry;
use super::super::types::ModuleError;
use super::super::unit::ModuleUnit;
use super::super::validation::{declaration_import_binding, validate_import_bindings};
use super::super::visibility::validate_import_visibility;
use super::validation::validate_symbol_collisions;

pub(super) use super::super::declarations::qualify_import_path;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleCompilationPlan {
    pub(super) local: Program,
    pub(super) caller: Program,
    pub(super) units: Vec<ModuleUnit>,
    friend_modules: HashSet<String>,
    package_identity: String,
    pub(super) registry: Arc<super::super::registry::DeclarationRegistry>,
    pub(super) role_dispatch_candidates: Vec<super::super::scope::RoleDispatchCandidate>,
}

impl ModuleCompilationPlan {
    pub fn local(&self) -> &Program {
        &self.local
    }

    pub fn caller(&self) -> &Program {
        &self.caller
    }

    pub fn package_identity(&self) -> &str {
        &self.package_identity
    }

    pub fn with_caller_program(&self, caller: Program) -> Self {
        let mut plan = self.clone();
        plan.caller = caller;
        plan.registry
            .annotate_program_headers(super::super::registry::ROOT_MODULE_PATH, &mut plan.caller);
        plan
    }

    pub fn units(&self) -> &[ModuleUnit] {
        &self.units
    }

    pub(crate) fn friend_modules(&self) -> &HashSet<String> {
        &self.friend_modules
    }

    pub(crate) fn has_friend_scope(&self) -> bool {
        !self.friend_modules.is_empty()
    }

    pub fn object_plan(&self) -> Result<ModuleObjectPlan, ModuleError> {
        build_object_plan(self, &[])
    }

    pub fn object_plan_with_generic_types(
        &self,
        generic_types: &[crate::ast::TypeName],
    ) -> Result<ModuleObjectPlan, ModuleError> {
        build_object_plan(self, generic_types)
    }

    pub fn implementation(&self) -> Program {
        let mut declarations = self.local.declarations.clone();
        let mut import_bindings =
            declarations.iter().filter_map(declaration_import_binding).collect::<HashSet<_>>();
        append_unique_imports(&mut declarations, &mut import_bindings, &self.caller.declarations);
        declarations.extend(
            self.caller
                .declarations
                .iter()
                .filter(|declaration| {
                    matches!(
                        declaration,
                        TopLevelDecl::ExternalVerb(verb)
                            if verb.module_import && verb.name.contains("::")
                    )
                })
                .cloned(),
        );
        for unit in &self.units {
            append_unique_imports(
                &mut declarations,
                &mut import_bindings,
                &unit.implementation().declarations,
            );
            declarations.extend(
                unit.implementation()
                    .declarations
                    .iter()
                    .filter(|declaration| {
                        !matches!(
                            declaration,
                            TopLevelDecl::OpenSibling(_) | TopLevelDecl::Import(_)
                        )
                    })
                    .cloned(),
            );
        }
        Program { file_metadata: Vec::new(), declarations }
    }
}

fn append_unique_imports(
    declarations: &mut Vec<TopLevelDecl>,
    bindings: &mut HashSet<String>,
    source: &[TopLevelDecl],
) {
    for declaration in source {
        let Some(binding) = declaration_import_binding(declaration) else { continue };
        if bindings.insert(binding) {
            declarations.push(declaration.clone());
        }
    }
}

pub fn build_compilation_plan(
    program: &Program,
    resolver: &ModuleResolver,
) -> Result<ModuleCompilationPlan, ModuleError> {
    build_compilation_plan_with_overlays(program, resolver, &HashMap::new())
}

pub fn build_compilation_plan_with_overlays(
    program: &Program,
    resolver: &ModuleResolver,
    overlays: &HashMap<std::path::PathBuf, String>,
) -> Result<ModuleCompilationPlan, ModuleError> {
    build_compilation_plan_with_overlays_and_scope_check(
        None,
        program,
        resolver,
        overlays,
        true,
        HashSet::new(),
    )
}

pub fn build_test_compilation_plan(
    program: &Program,
    resolver: &ModuleResolver,
) -> Result<ModuleCompilationPlan, ModuleError> {
    let friend_modules = program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Import(import) => Some(import.path.clone()),
            _ => None,
        })
        .collect();
    build_compilation_plan_with_overlays_and_scope_check(
        None,
        program,
        resolver,
        &HashMap::new(),
        true,
        friend_modules,
    )
}

pub(in crate::modules::aggregation) fn build_module_compilation_plan_with_overlays(
    module_path: &str,
    program: &Program,
    resolver: &ModuleResolver,
    overlays: &HashMap<std::path::PathBuf, String>,
) -> Result<ModuleCompilationPlan, ModuleError> {
    build_compilation_plan_with_overlays_and_scope_check(
        Some(module_path),
        program,
        resolver,
        overlays,
        false,
        HashSet::new(),
    )
}

fn build_compilation_plan_with_overlays_and_scope_check(
    importer_module_path: Option<&str>,
    program: &Program,
    resolver: &ModuleResolver,
    overlays: &HashMap<std::path::PathBuf, String>,
    validate_root_import_bindings: bool,
    friend_modules: HashSet<String>,
) -> Result<ModuleCompilationPlan, ModuleError> {
    let (program, friend_modules) = super::super::scope::bind_root_child_imports(
        program,
        importer_module_path,
        resolver,
        overlays,
        friend_modules,
    )?;
    let program = &program;
    let mut caller_declarations = Vec::new();
    let mut local_declarations = Vec::new();
    let mut units = Vec::new();
    let mut imported_paths = HashSet::new();
    let mut appended_symbols = HashSet::new();
    if validate_root_import_bindings && !opens_siblings(program) {
        validate_import_bindings(program)?;
    }
    collect_root_imports(
        program,
        importer_module_path,
        resolver,
        overlays,
        &mut imported_paths,
        &mut units,
        &mut local_declarations,
        &mut caller_declarations,
        &mut appended_symbols,
        &friend_modules,
    )?;
    validate_symbol_collisions(&local_declarations, &units)?;
    let role_dispatch_candidates = super::super::scope::check_plan_scopes(&units)?;
    super::super::scope::validate_root_ambiguity(program, &units)?;
    let mut plan = ModuleCompilationPlan {
        local: Program {
            file_metadata: program.file_metadata.clone(),
            declarations: local_declarations,
        },
        caller: Program {
            file_metadata: program.file_metadata.clone(),
            declarations: caller_declarations,
        },
        units,
        friend_modules,
        package_identity: resolver.package_identity().identity().to_owned(),
        registry: Arc::new(DeclarationRegistry::default()),
        role_dispatch_candidates,
    };
    super::annotation::annotate_plan(&mut plan, importer_module_path, resolver.session());
    Ok(plan)
}

/// A facade program (one that opens siblings) is not validated as a root.
fn opens_siblings(program: &Program) -> bool {
    program
        .declarations
        .iter()
        .any(|declaration| matches!(declaration, TopLevelDecl::OpenSibling(_)))
}

#[allow(clippy::too_many_arguments)]
fn collect_root_imports(
    program: &Program,
    importer_module_path: Option<&str>,
    resolver: &ModuleResolver,
    overlays: &HashMap<std::path::PathBuf, String>,
    imported_paths: &mut HashSet<String>,
    units: &mut Vec<ModuleUnit>,
    local_declarations: &mut Vec<TopLevelDecl>,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut HashSet<(String, String, String, Option<String>)>,
    friend_modules: &HashSet<String>,
) -> Result<(), ModuleError> {
    for declaration in &program.declarations {
        let TopLevelDecl::Import(import) = declaration else {
            local_declarations.push(declaration.clone());
            caller_declarations.push(declaration.clone());
            continue;
        };
        caller_declarations.push(declaration.clone());
        let namespace = import_namespace(import);
        let import_path = importer_module_path
            .map(|module_path| qualify_import_path(module_path, &import.path))
            .unwrap_or_else(|| import.path.clone());
        collect_unit(
            &import_path,
            program,
            resolver,
            overlays,
            imported_paths,
            units,
            caller_declarations,
            appended_symbols,
            namespace.as_deref(),
            import.is_open,
            &import.selected,
            friend_modules,
        )?;
    }
    Ok(())
}

fn import_namespace(import: &crate::ast::ImportDecl) -> Option<String> {
    Some(
        import
            .alias
            .clone()
            .or_else(|| import.path.rsplit("::").next().map(str::to_owned))
            .unwrap_or_else(|| import.path.clone()),
    )
}

#[allow(clippy::too_many_arguments)]
fn collect_unit(
    module_path: &str,
    importer: &Program,
    resolver: &ModuleResolver,
    overlays: &HashMap<std::path::PathBuf, String>,
    imported_paths: &mut HashSet<String>,
    units: &mut Vec<ModuleUnit>,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut HashSet<(String, String, String, Option<String>)>,
    namespace: Option<&str>,
    open_import: bool,
    selected: &[String],
    friend_modules: &HashSet<String>,
) -> Result<(), ModuleError> {
    let unit = super::super::unit::load_module_unit_with_overlays(resolver, module_path, overlays)?;
    let friend = friend_modules
        .iter()
        .any(|friend| module_path == friend || module_path.starts_with(&format!("{friend}::")));
    if !friend {
        validate_import_visibility(importer, module_path, namespace, &unit, resolver, overlays)?;
    }
    let first_load = imported_paths.insert(module_path.to_owned());
    if first_load {
        collect_imported_units(
            module_path,
            &unit,
            resolver,
            overlays,
            imported_paths,
            units,
            caller_declarations,
            appended_symbols,
            friend_modules,
        )?;
    }
    append_unit_declarations(
        &unit,
        module_path,
        caller_declarations,
        appended_symbols,
        namespace,
        friend,
        open_import,
        selected,
    );
    if first_load {
        units.push(unit);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn append_unit_declarations(
    unit: &ModuleUnit,
    module_path: &str,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut HashSet<(String, String, String, Option<String>)>,
    namespace: Option<&str>,
    friend: bool,
    open_import: bool,
    selected: &[String],
) {
    if friend {
        append_friend_unit_declarations(
            unit,
            module_path,
            caller_declarations,
            appended_symbols,
            namespace,
            open_import,
            selected,
        );
    } else {
        append_public_unit_declarations(
            unit,
            module_path,
            caller_declarations,
            appended_symbols,
            namespace,
            open_import,
            selected,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn append_friend_unit_declarations(
    unit: &ModuleUnit,
    module_path: &str,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut HashSet<(String, String, String, Option<String>)>,
    namespace: Option<&str>,
    open_import: bool,
    selected: &[String],
) {
    if selected.is_empty() {
        append_internal_declarations(
            caller_declarations,
            unit,
            module_path,
            namespace,
            appended_symbols,
        );
    }
    if !open_import && selected.is_empty() {
        return;
    }
    if selected.is_empty() {
        append_internal_declarations(
            caller_declarations,
            unit,
            module_path,
            None,
            appended_symbols,
        );
        return;
    }
    append_public_unit_declarations(
        unit,
        module_path,
        caller_declarations,
        appended_symbols,
        namespace,
        true,
        selected,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_public_unit_declarations(
    unit: &ModuleUnit,
    module_path: &str,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut HashSet<(String, String, String, Option<String>)>,
    namespace: Option<&str>,
    open_import: bool,
    selected: &[String],
) {
    append_public_declarations(
        caller_declarations,
        unit,
        module_path,
        namespace,
        selected,
        appended_symbols,
    );
    if open_import || !selected.is_empty() {
        append_public_declarations(
            caller_declarations,
            unit,
            module_path,
            None,
            selected,
            appended_symbols,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_imported_units(
    module_path: &str,
    unit: &ModuleUnit,
    resolver: &ModuleResolver,
    overlays: &HashMap<std::path::PathBuf, String>,
    imported_paths: &mut HashSet<String>,
    units: &mut Vec<ModuleUnit>,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut HashSet<(String, String, String, Option<String>)>,
    friend_modules: &HashSet<String>,
) -> Result<(), ModuleError> {
    for declaration in &unit.implementation().declarations {
        let TopLevelDecl::Import(import) = declaration else { continue };
        let import_path = qualify_import_path(module_path, &import.path);
        if import_path == module_path {
            // A binding of the unit's own modules (ADR-0110): already loaded.
            continue;
        }
        let imported_namespace = import_namespace(import);
        collect_unit(
            &import_path,
            unit.implementation(),
            resolver,
            overlays,
            imported_paths,
            units,
            caller_declarations,
            appended_symbols,
            imported_namespace.as_deref(),
            import.is_open,
            &import.selected,
            friend_modules,
        )?;
    }
    Ok(())
}
