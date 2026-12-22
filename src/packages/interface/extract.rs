use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::{Display, Formatter};
use std::fs;
use std::path::Path;

use super::canonical::TypeNames;
use super::model::{InterfaceItem, PackageInterface};
use crate::ast::{Effect, ImportDecl, MetaAttribute, Program, TopLevelDecl};
use crate::lexer::SourceSpan;
use crate::modules::{
    ModuleResolver, build_compilation_plan, exported_annotated_declarations, exported_declarations,
};
use crate::session::CompilationSession;

/// Why the interface of a package could not be read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InterfaceError {
    pub module: String,
    pub message: String,
}

impl Display for InterfaceError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "module `{}`: {}", self.module, self.message)
    }
}

impl std::error::Error for InterfaceError {}

/// The public interface of the package whose source root and dependencies
/// `resolver` names: every declaration its modules export, with its full
/// signature and every type by the identity it resolves to. Each module is
/// loaded the way a project that imports it loads it, in a compilation plan
/// whose annotation resolves every type name (ADR-0108); a module that cannot
/// be loaded, or a type that resolves to no declaration, is an error and the
/// interface is not read. A type of a dependency is written with the
/// compatibility series of its version in `dependency_series`, by canonical
/// package (REQ-PKG-0086); a dependency missing from it is an error too. A
/// module is a directory with its facade, or a
/// source file at the root other than the package roots `main.act` and
/// `lib.act`, which hold no declarations of their own (the `open` lines of
/// `lib.act` only name modules; ADR-0140).
///
/// REQ-PKG-0047, REQ-PKG-0048, REQ-PKG-0064, REQ-PKG-0086
pub fn resolved_package_interface(
    resolver: &ModuleResolver,
    dependency_series: &BTreeMap<String, String>,
) -> Result<PackageInterface, InterfaceError> {
    let resolver = match resolver.session() {
        Some(_) => resolver.clone(),
        None => resolver.clone().with_session(CompilationSession::new()),
    };
    let names =
        TypeNames { package: resolver.package_identity().identity(), series: dependency_series };
    let mut items = Vec::new();
    for module in module_names(&resolver.source_root) {
        items.extend(module_items(&resolver, &names, &module)?);
    }
    Ok(PackageInterface::from_items(items))
}

/// The items `module` exports, read from the plan of a program that imports
/// the module and nothing else.
///
/// REQ-PKG-0047, REQ-PKG-0048
fn module_items(
    resolver: &ModuleResolver,
    names: &TypeNames<'_>,
    module: &str,
) -> Result<Vec<InterfaceItem>, InterfaceError> {
    let failure = |message: String| InterfaceError { module: module.to_owned(), message };
    let importer = Program {
        file_metadata: Vec::new(),
        declarations: vec![TopLevelDecl::Import(ImportDecl {
            path: module.to_owned(),
            alias: None,
            is_open: false,
            selected: Vec::new(),
            grouped: false,
            span: SourceSpan::new(0, 0),
        })],
    };
    let plan =
        build_compilation_plan(&importer, resolver).map_err(|error| failure(error.to_string()))?;
    let unit = plan.units().iter().find(|unit| unit.identity().module_path() == module);
    let unit = unit.unwrap_or_else(|| {
        panic!("internal compiler error: the plan that imports `{module}` has no unit for it")
    });
    let exported = exported_annotated_declarations(resolver, unit)
        .map_err(|error| failure(error.to_string()))?;
    let mut items = Vec::new();
    for exported in &exported {
        items.extend(names.item_of(module, &exported.declaration).map_err(failure)?);
    }
    Ok(items)
}

/// The effect set of the package whose sources are under `source_root`: the
/// union of the effects of its public verbs, role methods and `perform`
/// methods, sorted by name. It is read from the exported declarations as they
/// are parsed, with no dependency and no compilation plan, because an effect
/// is declared by name and does not depend on what a type resolves to; it is
/// the effect set of the interface of the same sources. Loading a project
/// reads it for each registry dependency (REQ-EFF-0003).
///
/// REQ-EFF-0001, REQ-EFF-0003
pub fn package_effect_set(source_root: &Path) -> Result<Vec<Effect>, InterfaceError> {
    let resolver = ModuleResolver::new(source_root);
    let mut names = BTreeSet::new();
    for module in module_names(source_root) {
        let exported =
            exported_declarations(&resolver, &module, &HashMap::new()).map_err(|error| {
                InterfaceError { module: module.clone(), message: error.to_string() }
            })?;
        for exported in &exported {
            names.extend(declaration_effects(&exported.declaration));
        }
    }
    Ok(names.iter().filter_map(|name| Effect::parse(name)).collect())
}

/// The effects a public declaration performs: those of a verb, or of the
/// methods of a role or of a `perform`.
fn declaration_effects(declaration: &TopLevelDecl) -> Vec<String> {
    match declaration {
        TopLevelDecl::Verb(verb) => declared_effects(&verb.metadata),
        TopLevelDecl::ExternalVerb(verb) => declared_effects(&verb.metadata),
        TopLevelDecl::Role(role) => {
            role.methods.iter().flat_map(|method| declared_effects(&method.metadata)).collect()
        }
        TopLevelDecl::Perform(perform) => {
            perform.methods.iter().flat_map(|method| declared_effects(&method.metadata)).collect()
        }
        _ => Vec::new(),
    }
}

/// The effects a verb declares with `meta effect(...)`, sorted and without
/// duplicates.
pub(super) fn declared_effects(metadata: &[MetaAttribute]) -> Vec<String> {
    let mut effects = metadata
        .iter()
        .filter_map(|attribute| match attribute {
            MetaAttribute::Effect(effect) => Some(effect.name().to_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();
    effects.sort();
    effects.dedup();
    effects
}

fn module_names(source_root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(source_root) else { return Vec::new() };
    let mut names = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_stem()?.to_str()?.to_owned();
            let is_module = if path.is_dir() {
                path.join(format!("{name}.act")).is_file()
            } else {
                path.extension().is_some_and(|extension| extension == "act")
                    && name != "main"
                    && name != "lib"
            };
            is_module.then_some(name)
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}
