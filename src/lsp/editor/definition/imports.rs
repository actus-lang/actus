//! The definitions that the imports of a program offer under a name.

use std::path::Path;

use crate::ast::{Program, TopLevelDecl};
use crate::modules::ModuleResolver;
use crate::project::check::OpenSources;

use super::lookup::{DefinitionLocation, location, top_level_span};
use crate::lsp::editor::uri::path_to_file_uri;

/// The definitions of `qualified_name` that the imports of the program offer: one
/// for a name qualified by the binding of an import, and one per `open` import that
/// exports an unqualified name (REQ-DIAG-0019).
pub(super) fn imported_definitions(
    current_path: &Path,
    program: &Program,
    qualified_name: &str,
    overlays: &OpenSources,
) -> Vec<DefinitionLocation> {
    let (namespace, name) = qualified_name
        .rsplit_once("::")
        .map_or((None, qualified_name), |(namespace, name)| (Some(namespace), name));
    let Ok(configuration) = overlays.configuration_of(current_path) else { return Vec::new() };
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_canonical_packages(configuration.canonical_packages(), configuration.package_name());
    let mut found = Vec::new();
    for declaration in &program.declarations {
        let TopLevelDecl::Import(import) = declaration else { continue };
        let binding = import.alias.as_deref().or_else(|| import.path.rsplit("::").next());
        if let Some(namespace) = namespace {
            if binding != Some(namespace) {
                continue;
            }
        } else if !import.is_open {
            continue;
        }
        if let Some(location) = import_definition(&resolver, &import.path, name, overlays) {
            found.push(location);
        }
    }
    found
}

/// The definition of `name` in the module `module_path` that an import names.
fn import_definition(
    resolver: &ModuleResolver,
    module_path: &str,
    name: &str,
    overlays: &OpenSources,
) -> Option<DefinitionLocation> {
    let exports =
        crate::modules::exports_module_with_overlays(resolver, module_path, overlays).ok()?;
    if !exports.symbols.iter().any(|symbol| symbol.name == name) {
        return None;
    }
    let unit =
        crate::modules::load_module_unit_with_overlays(resolver, module_path, overlays).ok()?;
    for source in unit.sources() {
        let path = source.path();
        let module_source = crate::lsp::editor::module_scope::source_for_path(path, overlays)?;
        if !exports.symbols.iter().any(|symbol| symbol.name == name && symbol.source == path) {
            continue;
        }
        let documentation_program = crate::parser::parse(crate::lexer::scan(&module_source).0).ok();
        if let Some(span) = top_level_span(&module_source, source.program(), name) {
            return Some(location(
                &path_to_file_uri(path),
                &module_source,
                span,
                documentation_program.as_ref().and_then(|program| {
                    crate::lsp::editor::hover::contract_documentation_for_name(program, name)
                }),
            ));
        }
    }
    None
}

/// Whether `namespace` is the binding of an import of `program`: the name written
/// before `::` then names that module, and no declaration of the file itself.
///
/// REQ-DIAG-0019
pub(in crate::lsp::editor) fn is_import_binding(program: &Program, namespace: &str) -> bool {
    program.declarations.iter().any(|declaration| {
        let TopLevelDecl::Import(import) = declaration else { return false };
        let binding = import.alias.as_deref().or_else(|| import.path.rsplit("::").next());
        binding == Some(namespace)
    })
}
