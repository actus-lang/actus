use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use crate::ast::{Program, TopLevelDecl};

use super::super::super::resolver::ModuleResolver;
use super::super::objects::{ModuleObjectPlan, build_object_plan};
use super::super::registry::DeclarationRegistry;
use super::super::types::ModuleError;
use super::super::unit::ModuleUnit;
use super::super::validation::{declaration_import_binding, validate_import_bindings};
use super::collection::{collect_root_imports, is_friend};
use super::validation::validate_symbol_collisions;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleCompilationPlan {
    pub(super) local: Program,
    pub(super) caller: Program,
    pub(super) units: Vec<ModuleUnit>,
    friend_modules: BTreeSet<String>,
    package_identity: String,
    pub(in crate::modules::aggregation) registry: Arc<super::super::registry::DeclarationRegistry>,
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

    /// The package that declares the imported module `module_path`.
    pub(super) fn package_of(&self, module_path: &str) -> &str {
        let units = self.units.iter().map(super::super::unit::ModuleUnit::identity);
        let unit = units.into_iter().find(|unit| unit.module_path() == module_path);
        unit.expect("a unit of the object plan is a unit of the plan").package()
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

    pub(crate) fn friend_modules(&self) -> &BTreeSet<String> {
        &self.friend_modules
    }

    /// Whether `module_path` is a module that the program of the plan tests, or a child of one.
    pub(in crate::modules::aggregation) fn is_friend(&self, module_path: &str) -> bool {
        is_friend(module_path, &self.friend_modules)
    }

    pub(crate) fn has_friend_scope(&self) -> bool {
        !self.friend_modules.is_empty()
    }

    pub fn object_plan(&self) -> Result<ModuleObjectPlan, ModuleError> {
        build_object_plan(self, super::performances::declared_performances(self))
    }

    pub fn implementation(&self) -> Program {
        let mut declarations = self.local.declarations.clone();
        let mut import_bindings =
            declarations.iter().filter_map(declaration_import_binding).collect::<BTreeSet<_>>();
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
    bindings: &mut BTreeSet<String>,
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
        BTreeSet::new(),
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
        BTreeSet::new(),
    )
}

fn build_compilation_plan_with_overlays_and_scope_check(
    importer_module_path: Option<&str>,
    program: &Program,
    resolver: &ModuleResolver,
    overlays: &HashMap<std::path::PathBuf, String>,
    validate_root_import_bindings: bool,
    friend_modules: BTreeSet<String>,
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
    let mut imported_paths = BTreeSet::new();
    let mut appended_symbols = BTreeSet::new();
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
