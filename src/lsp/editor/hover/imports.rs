//! The declarations that the imports of a program offer under a name, for hover.

use crate::configuration::CompilerConfiguration;
use crate::modules::ModuleResolver;
use crate::parser::parse;
use crate::project::check::OpenSources;
use crate::target::TargetSpec;

use super::super::uri::file_uri_to_path;
use super::lookup::{declaration_info, declaration_name};
use super::model::SymbolInfo;
use crate::ast::{Program, TopLevelDecl};

/// The declarations that the imports of the program export under `name`, each with
/// the module that offers it. A name written with a namespace (`right::Header`) is
/// found only in the module that namespace names, so two modules that export one name
/// never answer for each other (REQ-MOD-0011); an unqualified name found in several
/// modules has several offers (REQ-DIAG-0019).
pub(super) fn imported_infos(
    uri: &str,
    program: &Program,
    namespace: Option<&str>,
    name: &str,
    overlays: &OpenSources,
    target: &TargetSpec,
) -> Vec<(String, SymbolInfo)> {
    let Some(current_path) = file_uri_to_path(uri) else { return Vec::new() };
    let Ok(configuration) = CompilerConfiguration::from_input_path_with_lockfile_policy(
        &current_path,
        overlays.policy(),
    ) else {
        return Vec::new();
    };
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_canonical_packages(configuration.canonical_packages(), configuration.package_name());
    let mut offers = Vec::new();
    for declaration in &program.declarations {
        let TopLevelDecl::Import(import) = declaration else { continue };
        let binding = import.alias.as_deref().or_else(|| import.path.rsplit("::").next());
        if namespace.is_some() && binding != namespace {
            continue;
        }
        let Some(found) = import_info(&resolver, &import.path, name, overlays, target) else {
            return offers;
        };
        if let Some(info) = found {
            offers.push((import.path.clone(), info));
        }
    }
    offers
}

/// The declaration of `name` in the module `module_path`; the outer `None` is a
/// module that cannot be read.
fn import_info(
    resolver: &ModuleResolver,
    module_path: &str,
    name: &str,
    overlays: &OpenSources,
    target: &TargetSpec,
) -> Option<Option<SymbolInfo>> {
    let exports =
        crate::modules::exports_module_with_overlays(resolver, module_path, overlays).ok()?;
    let unit =
        crate::modules::load_module_unit_with_overlays(resolver, module_path, overlays).ok()?;
    for source in unit.sources() {
        let path = source.path();
        if !exports.symbols.iter().any(|symbol| symbol.name == name && symbol.source == path) {
            continue;
        }
        let module_source = super::super::module_scope::source_for_path(path, overlays)?;
        let module_program = crate::semantic::filter_program_for_target_checked(
            &parse(crate::lexer::scan(&module_source).0).ok()?,
            target,
        )
        .ok()?;
        if let Some(declaration) = module_program
            .declarations
            .iter()
            .find(|declaration| declaration_name(declaration) == Some(name))
        {
            return Some(declaration_info(&module_source, declaration, name));
        }
    }
    Some(None)
}
