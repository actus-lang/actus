//! The programs of the modules that the imports of a document offer, for the
//! members of a struct that another module declares.

use crate::ast::Program;
use crate::lexer::scan;
use crate::modules::ModuleResolver;
use crate::parser::parse;
use crate::project::check::OpenSources;

use crate::lsp::editor::uri::file_uri_to_path;

/// The module resolver of the package that holds the document `uri`.
pub(super) fn module_resolver(uri: &str, overlays: &OpenSources) -> Option<ModuleResolver> {
    let configuration = overlays.configuration_of(&file_uri_to_path(uri)?).ok()?;
    Some(
        ModuleResolver::with_dependencies_and_runtime(
            configuration.source_root(),
            configuration.dependency_roots(),
            configuration.runtime_source_root(),
            configuration.runtime_module_roots(),
        )
        .with_canonical_packages(configuration.canonical_packages(), configuration.package_name()),
    )
}

/// The programs of the files of the imported modules that export `name`: of the
/// import bound as `qualifier`, or of every `open` import when there is none. The
/// imports are those of `program`.
///
/// REQ-DIAG-0022
pub(super) fn exporting_programs(
    uri: &str,
    program: &Program,
    qualifier: Option<&str>,
    name: &str,
    overlays: &OpenSources,
) -> Vec<Program> {
    let Some(resolver) = module_resolver(uri, overlays) else { return Vec::new() };
    let mut found = Vec::new();
    for declaration in &program.declarations {
        let crate::ast::TopLevelDecl::Import(import) = declaration else { continue };
        let binding = import.alias.as_deref().or_else(|| import.path.rsplit("::").next());
        let wanted = match qualifier {
            Some(qualifier) => binding == Some(qualifier),
            None => import.is_open,
        };
        if wanted {
            found.extend(module_programs(&resolver, &import.path, name, overlays));
        }
    }
    found
}

/// The programs of the files of `module_path` that export `name`.
fn module_programs(
    resolver: &ModuleResolver,
    module_path: &str,
    name: &str,
    overlays: &OpenSources,
) -> Vec<Program> {
    let Ok(exports) = crate::modules::exports_module_with_overlays(resolver, module_path, overlays)
    else {
        return Vec::new();
    };
    let Ok(unit) = crate::modules::load_module_unit_with_overlays(resolver, module_path, overlays)
    else {
        return Vec::new();
    };
    unit.sources()
        .iter()
        .filter(|file| {
            exports.symbols.iter().any(|symbol| symbol.name == name && symbol.source == file.path())
        })
        .filter_map(|file| {
            let source = crate::lsp::editor::module_scope::source_for_path(file.path(), overlays)?;
            let mut program = parse(scan(&source).0).ok()?;
            super::items::resolve_names(&mut program);
            Some(program)
        })
        .collect()
}
