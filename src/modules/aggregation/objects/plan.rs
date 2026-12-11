use std::collections::HashSet;

use crate::ast::{PerformDecl, Program, TopLevelDecl};

use super::super::identity::ModuleNamespace;
use super::super::plan::{ModuleCompilationPlan, append_known_performances};
use super::super::types::ModuleError;
use super::types::{declaration_key, declared_name, type_key};
use super::units::dependency_declaration;
pub use super::units::{ModuleObjectOwner, ModuleObjectUnit};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleObjectPlan {
    units: Vec<ModuleObjectUnit>,
    /// Every performance that a unit of the plan makes.
    performances: Vec<PerformDecl>,
    package_identity: String,
}
impl ModuleObjectPlan {
    pub fn units(&self) -> &[ModuleObjectUnit] {
        &self.units
    }

    pub(crate) fn package_identity(&self) -> &str {
        &self.package_identity
    }

    /// `program`, which is the one of a unit, with every type, role and performance of the other
    /// units, the private ones too. An instance of a generic verb of the unit can be made for any
    /// of these types, and a name stands for one of them only: a name that two modules declare is
    /// spelled with its module (REQ-TYPE-0026).
    ///
    /// REQ-MOD-0028
    pub(crate) fn with_every_type(&self, program: &Program) -> Program {
        let mut declarations = program.declarations.clone();
        let mut known = declarations.iter().filter_map(type_key).collect::<HashSet<_>>();
        for declaration in self.units.iter().flat_map(|unit| &unit.program.declarations) {
            if type_key(declaration).is_some_and(|key| known.insert(key)) {
                declarations.push(declaration.clone());
            }
        }
        let mut complete = Program { file_metadata: program.file_metadata.clone(), declarations };
        append_known_performances(&mut complete, &self.performances);
        complete
    }
}
pub(in crate::modules::aggregation) fn build_object_plan(
    compilation: &ModuleCompilationPlan,
    performances: Vec<PerformDecl>,
) -> Result<ModuleObjectPlan, ModuleError> {
    let mut units = vec![ModuleObjectUnit {
        owner: ModuleObjectOwner::Root,
        namespace: ModuleNamespace::root(),
        program: compilation.caller().clone(),
        exported_verbs: Vec::new(),
    }];
    let mut imported = compilation.units().iter().collect::<Vec<_>>();
    imported
        .sort_by(|left, right| left.identity().module_path().cmp(right.identity().module_path()));
    for module in imported {
        let module_path = module.identity().module_path().to_owned();
        let internal_scope = module_is_reachable_from_friend_scope(compilation, module);
        let exported_verbs = exported_implementation_names(module, internal_scope);
        let mut program = implementation_declarations(module, compilation);
        append_known_performances(&mut program, &performances);
        units.push(ModuleObjectUnit {
            owner: ModuleObjectOwner::Imported { module_path },
            namespace: module.identity().namespace().clone(),
            program,
            exported_verbs,
        });
    }
    let package_identity = compilation.package_identity().to_owned();
    Ok(ModuleObjectPlan { units, performances, package_identity })
}

fn module_is_reachable_from_friend_scope(
    compilation: &ModuleCompilationPlan,
    module: &super::super::unit::ModuleUnit,
) -> bool {
    let target = module.identity().module_path();
    let mut pending = compilation.friend_modules().iter().cloned().collect::<Vec<_>>();
    let mut visited = HashSet::new();
    while let Some(current) = pending.pop() {
        if !visited.insert(current.clone()) {
            continue;
        }
        if current == target || target.starts_with(&format!("{current}::")) {
            return true;
        }
        let Some(unit) =
            compilation.units().iter().find(|unit| unit.identity().module_path() == current)
        else {
            continue;
        };
        for declaration in &unit.implementation().declarations {
            let crate::ast::TopLevelDecl::Import(import) = declaration else { continue };
            pending.push(super::super::plan::qualify_import_path(&current, &import.path));
        }
    }
    false
}

fn exported_implementation_names(
    module: &super::super::unit::ModuleUnit,
    internal_scope: bool,
) -> Vec<String> {
    module
        .implementation()
        .declarations
        .iter()
        .filter_map(|declaration| {
            let TopLevelDecl::Verb(verb) = declaration else { return None };
            (internal_scope || verb.is_open).then(|| verb.name.clone())
        })
        .collect()
}

fn implementation_declarations(
    module: &super::super::unit::ModuleUnit,
    compilation: &ModuleCompilationPlan,
) -> Program {
    let local_declarations = module
        .implementation()
        .declarations
        .iter()
        .filter(|declaration| !matches!(declaration, TopLevelDecl::OpenSibling(_)))
        .cloned()
        .collect::<Vec<_>>();
    let mut declarations = local_declarations
        .iter()
        .filter(|declaration| matches!(declaration, TopLevelDecl::Import(_)))
        .cloned()
        .collect::<Vec<_>>();
    let mut imported_paths = HashSet::new();
    let mut declaration_identities =
        local_declarations.iter().filter_map(declaration_key).collect::<HashSet<_>>();
    append_imported_declarations(
        module,
        module,
        compilation,
        &mut imported_paths,
        &mut declaration_identities,
        &mut declarations,
    );
    declarations.extend(
        local_declarations
            .into_iter()
            .filter(|declaration| !matches!(declaration, TopLevelDecl::Import(_))),
    );
    append_friend_import_aliases(
        module,
        compilation,
        &mut declaration_identities,
        &mut declarations,
    );
    append_shared_internal_declarations(
        compilation,
        &mut declaration_identities,
        &mut declarations,
    );
    Program { file_metadata: Vec::new(), declarations }
}

fn append_friend_import_aliases(
    module: &super::super::unit::ModuleUnit,
    compilation: &ModuleCompilationPlan,
    declaration_identities: &mut HashSet<(String, String)>,
    declarations: &mut Vec<TopLevelDecl>,
) {
    let local = module
        .implementation()
        .declarations
        .iter()
        .filter(|declaration| {
            matches!(declaration, TopLevelDecl::Verb(_) | TopLevelDecl::ExternalVerb(_))
        })
        .collect::<Vec<_>>();
    for import in module.implementation().declarations.iter().filter_map(|declaration| {
        let TopLevelDecl::Import(import) = declaration else { return None };
        if import.is_open {
            return None;
        }
        let path =
            super::super::plan::qualify_import_path(module.identity().module_path(), &import.path);
        let friend = compilation
            .friend_modules()
            .iter()
            .any(|root| path == *root || path.starts_with(&format!("{root}::")));
        friend.then(|| {
            import.alias.clone().or_else(|| import.path.rsplit("::").next().map(str::to_owned))
        })
    }) {
        let Some(namespace) = import else { continue };
        for declaration in &local {
            let imported = dependency_declaration(
                declaration,
                Some(&namespace),
                module.identity().namespace().symbol_prefix(),
                &module.implementation().declarations,
            );
            let Some(key) = declaration_key(&imported) else { continue };
            if declaration_identities.insert(key) {
                declarations.push(imported);
            }
        }
    }
}

fn append_shared_internal_declarations(
    compilation: &ModuleCompilationPlan,
    declaration_identities: &mut HashSet<(String, String)>,
    declarations: &mut Vec<TopLevelDecl>,
) {
    if compilation.friend_modules().is_empty() {
        return;
    }
    for declaration in &compilation.caller().declarations {
        let include = match declaration {
            TopLevelDecl::Constant(_)
            | TopLevelDecl::Struct(_)
            | TopLevelDecl::Enum(_)
            | TopLevelDecl::Pack(_)
            | TopLevelDecl::Role(_) => true,
            TopLevelDecl::ExternalVerb(verb) => verb.module_import,
            _ => false,
        };
        if !include {
            continue;
        }
        let Some(identity) = declaration_key(declaration) else { continue };
        if declaration_identities.insert(identity) {
            declarations.push(declaration.clone());
        }
    }
}

fn append_imported_declarations(
    owner: &super::super::unit::ModuleUnit,
    module: &super::super::unit::ModuleUnit,
    compilation: &ModuleCompilationPlan,
    imported_paths: &mut HashSet<String>,
    declaration_identities: &mut HashSet<(String, String)>,
    declarations: &mut Vec<TopLevelDecl>,
) {
    let imports = imported_dependencies(module, compilation);
    for (dependency, namespace, open_import, selected) in imports {
        // A unit's binding of its own modules (ADR-0110) is internal to that
        // unit; it neither reaches nor namespaces anything in a dependent.
        if dependency.identity().module_path() == module.identity().module_path()
            && !std::ptr::eq(module, owner)
        {
            continue;
        }
        let first_visit = imported_paths.insert(dependency.identity().module_path().to_owned());
        append_dependency_imports(dependency, declarations);
        append_dependency_declarations(
            module,
            compilation,
            dependency,
            namespace.as_deref(),
            open_import,
            &selected,
            declaration_identities,
            declarations,
        );
        if first_visit {
            append_imported_declarations(
                owner,
                dependency,
                compilation,
                imported_paths,
                declaration_identities,
                declarations,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn append_dependency_declarations(
    module: &super::super::unit::ModuleUnit,
    compilation: &ModuleCompilationPlan,
    dependency: &super::super::unit::ModuleUnit,
    namespace: Option<&str>,
    open_import: bool,
    selected: &[String],
    declaration_identities: &mut HashSet<(String, String)>,
    declarations: &mut Vec<TopLevelDecl>,
) {
    let module_path = module.identity().module_path();
    let dependency_path = dependency.identity().module_path();
    let parent_scope = module_path == dependency_path
        || module_path.starts_with(&format!("{dependency_path}::"))
        || dependency_path.starts_with(&format!("{module_path}::"));
    let friend = selected.is_empty()
        && !open_import
        && (parent_scope
            || compilation.friend_modules().iter().any(|friend| {
                dependency_path == friend || dependency_path.starts_with(&format!("{friend}::"))
            }));
    for declaration in &dependency.implementation().declarations {
        append_dependency_declaration(
            dependency,
            declaration,
            namespace,
            open_import,
            selected,
            friend,
            declaration_identities,
            declarations,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn append_dependency_declaration(
    dependency: &super::super::unit::ModuleUnit,
    declaration: &TopLevelDecl,
    namespace: Option<&str>,
    open_import: bool,
    selected: &[String],
    friend: bool,
    declaration_identities: &mut HashSet<(String, String)>,
    declarations: &mut Vec<TopLevelDecl>,
) {
    if !selected.is_empty()
        && declared_name(declaration)
            .is_none_or(|(_, name)| !selected.iter().any(|item| item == &name))
    {
        return;
    }
    // The performances of every unit are appended together, by `append_known_performances`.
    if matches!(declaration, TopLevelDecl::Perform(_)) {
        return;
    }
    // Every import binds its namespace, as the root caller's imports do, so a
    // qualified call names the dependency's declaration (generic ones included).
    // The bare names of an import that is neither open nor selecting are there
    // too, so that `check_role_dispatches` can say of a call which import it
    // lacks.
    let Some(exported) =
        exported_dependency_declaration(dependency, declaration, friend, namespace)
    else {
        return;
    };
    append_declaration_if_new(exported, declaration_identities, declarations);
    if open_import || !selected.is_empty() || !friend {
        let Some(opened) = exported_dependency_declaration(dependency, declaration, false, None)
        else {
            return;
        };
        append_declaration_if_new(opened, declaration_identities, declarations);
    }
}

fn append_declaration_if_new(
    declaration: TopLevelDecl,
    declaration_identities: &mut HashSet<(String, String)>,
    declarations: &mut Vec<TopLevelDecl>,
) {
    let Some(identity) = declaration_key(&declaration) else { return };
    if declaration_identities.insert(identity) {
        declarations.push(declaration);
    }
}

fn append_dependency_imports(
    dependency: &super::super::unit::ModuleUnit,
    declarations: &mut Vec<TopLevelDecl>,
) {
    for declaration in &dependency.implementation().declarations {
        let TopLevelDecl::Import(import) = declaration else { continue };
        if import.is_open {
            continue;
        }
        let mut imported = import.clone();
        imported.path = super::super::plan::qualify_import_path(
            dependency.identity().module_path(),
            &import.path,
        );
        if imported.path == dependency.identity().module_path() {
            continue;
        }
        let already_present = declarations.iter().any(|declaration| {
            let TopLevelDecl::Import(existing) = declaration else { return false };
            import_binding(existing) == import_binding(&imported)
                && existing.is_open == imported.is_open
        });
        if !already_present {
            declarations.push(TopLevelDecl::Import(imported));
        }
    }
}

fn imported_dependencies<'a>(
    module: &super::super::unit::ModuleUnit,
    compilation: &'a ModuleCompilationPlan,
) -> Vec<(&'a super::super::unit::ModuleUnit, Option<String>, bool, Vec<String>)> {
    module
        .implementation()
        .declarations
        .iter()
        .filter_map(|declaration| {
            let TopLevelDecl::Import(import) = declaration else { return None };
            let import_path = super::super::plan::qualify_import_path(
                module.identity().module_path(),
                &import.path,
            );
            let unit = compilation
                .units()
                .iter()
                .find(|unit| unit.identity().module_path() == import_path)?;
            let namespace = Some({
                import.alias.clone().or_else(|| import.path.rsplit("::").next().map(str::to_owned))
            });
            Some((unit, namespace.flatten(), import.is_open, import.selected.clone()))
        })
        .collect()
}

fn import_binding(import: &crate::ast::ImportDecl) -> String {
    import
        .alias
        .clone()
        .or_else(|| import.path.rsplit("::").next().map(str::to_owned))
        .unwrap_or_else(|| import.path.clone())
}

fn exported_dependency_declaration(
    dependency: &super::super::unit::ModuleUnit,
    declaration: &TopLevelDecl,
    friend: bool,
    namespace: Option<&str>,
) -> Option<TopLevelDecl> {
    let (kind, name) = declared_name(declaration)?;
    (friend || dependency.exports().contains(kind, &name)).then(|| {
        dependency_declaration(
            declaration,
            namespace,
            dependency.identity().namespace().symbol_prefix(),
            &dependency.implementation().declarations,
        )
    })
}
