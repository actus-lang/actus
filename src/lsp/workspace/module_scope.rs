use std::path::Path;

use crate::ast::{Program, TopLevelDecl};
use crate::configuration::CompilerConfiguration;
use crate::modules::{ModuleResolver, exports_module_with_overlays};
use crate::project_check::OpenSources;

use super::uri::file_uri_to_path;

pub(in crate::lsp) fn internal_symbols(program: &Program) -> Vec<String> {
    program.declarations.iter().filter_map(declaration_name).map(str::to_owned).collect()
}

pub(in crate::lsp) fn imported_public_symbols(
    uri: &str,
    program: &Program,
    overlays: &OpenSources,
    namespace: Option<&str>,
) -> Vec<String> {
    let Some(path) = file_uri_to_path(uri) else { return Vec::new() };
    let Ok(configuration) =
        CompilerConfiguration::from_input_path_with_lockfile_policy(&path, overlays.policy())
    else {
        return Vec::new();
    };
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_registry_dependencies(configuration.registry_dependency_names())
    .with_canonical_packages(configuration.canonical_packages(), configuration.package_name());
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Import(import) => Some(import),
            _ => None,
        })
        .filter_map(|import| {
            let binding = import.alias.as_deref().or_else(|| import.path.rsplit("::").next())?;
            if namespace.is_some_and(|value| value != binding) {
                return None;
            }
            let exports = exports_module_with_overlays(&resolver, &import.path, overlays).ok()?;
            let qualified = !import.is_open && namespace.is_none();
            Some(exports.symbols.into_iter().map(move |symbol| {
                if qualified { format!("{binding}::{}", symbol.name) } else { symbol.name }
            }))
        })
        .flatten()
        .collect()
}

pub(in crate::lsp) fn source_for_path(path: &Path, overlays: &OpenSources) -> Option<String> {
    overlays.get(path).cloned().or_else(|| std::fs::read_to_string(path).ok())
}

fn declaration_name(declaration: &TopLevelDecl) -> Option<&str> {
    match declaration {
        TopLevelDecl::Verb(value) => Some(&value.name),
        TopLevelDecl::ExternalVerb(value) => Some(&value.name),
        TopLevelDecl::Struct(value) => Some(&value.name),
        TopLevelDecl::Enum(value) => Some(&value.name),
        TopLevelDecl::Role(value) => Some(&value.name),
        TopLevelDecl::Pack(value) => Some(&value.name),
        _ => None,
    }
}
