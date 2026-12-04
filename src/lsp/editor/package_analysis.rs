//! Analyzes the package module of an opened document.
//!
//! The document is analyzed as part of its module, with the open documents as
//! the text of their files, through a compilation session whose source map
//! places a failure on the file that holds it (BUG-0175). A document outside
//! a package is not analyzed here.

use std::fs;
use std::path::{Path, PathBuf};

use crate::configuration::CompilerConfiguration;
use crate::modules::{ModuleError, ModuleResolver};
use crate::session::{CompilationSession, SourceOverlays};
use crate::target::TargetSpec;

use super::uri::file_uri_to_path;

/// The outcome of analyzing the package module of a document, with what is
/// needed to place a failure on the file that holds it.
pub(super) struct PackageAnalysis {
    pub(super) result: Result<(), ModuleError>,
    pub(super) session: CompilationSession,
    pub(super) opened: PathBuf,
    pub(super) project_root: PathBuf,
    pub(super) module_roots: Vec<PathBuf>,
}

/// The compilation session of one analysis: the open documents are the text of
/// their files, like the overlays of `actus check` (ADR-0127).
fn analysis_session(overlays: &std::collections::HashMap<PathBuf, String>) -> CompilationSession {
    let mut files = SourceOverlays::new();
    for (path, text) in overlays {
        files.insert(path, text.as_str());
    }
    CompilationSession::with_overlays(files)
}

/// The roots whose directories are modules: the package, the runtime and the
/// dependencies.
fn module_roots(configuration: &CompilerConfiguration) -> Vec<PathBuf> {
    let mut roots = vec![configuration.source_root().to_owned()];
    roots.extend(configuration.runtime_source_root().map(Path::to_owned));
    roots.extend(configuration.dependency_roots().values().cloned());
    roots
}

pub(super) fn analyze_test_fixture(
    uri: &str,
    source: &str,
    program: &crate::ast::Program,
    overlays: &std::collections::HashMap<PathBuf, String>,
    target: &TargetSpec,
) -> Option<PackageAnalysis> {
    let path = file_uri_to_path(uri)?;
    let configuration = match CompilerConfiguration::from_input_path_read_only(&path) {
        Ok(configuration) => configuration,
        Err(_) => return None,
    };
    let session = analysis_session(overlays);
    let analysis = |result| PackageAnalysis {
        result,
        session: session.clone(),
        opened: path.clone(),
        project_root: configuration.project_root().to_owned(),
        module_roots: module_roots(&configuration),
    };
    let syntax_fixture_roots = [
        configuration.project_root().join("tests/fixtures/formatter"),
        configuration.project_root().join("tests/fixtures/parser"),
    ];
    if syntax_fixture_roots.iter().any(|root| path.starts_with(root)) {
        return Some(analysis(Ok(())));
    }
    let tests_root = configuration.project_root().join("tests");
    if !path.starts_with(tests_root) {
        return None;
    }
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_session(session.clone());
    // The document is parsed through the session so that its spans are in the
    // same space as those of the files it imports.
    let program = session_program(&session, &path, source, program);
    let result = crate::modules::analyze_with_imports_for_target(&program, &resolver, target);
    Some(analysis(result.map(|_| ())))
}

/// The document parsed through `session`, or `program` when it does not parse.
fn session_program(
    session: &CompilationSession,
    path: &Path,
    source: &str,
    program: &crate::ast::Program,
) -> crate::ast::Program {
    session.parse(path, source).program().unwrap_or_else(|_| program.clone())
}

pub(super) fn analyze_package_module(
    uri: &str,
    source: &str,
    program: &crate::ast::Program,
    overlays: &std::collections::HashMap<PathBuf, String>,
    target: &TargetSpec,
) -> Option<PackageAnalysis> {
    let path = file_uri_to_path(uri)?;
    let configuration = match CompilerConfiguration::from_input_path_read_only(&path) {
        Ok(configuration) => configuration,
        Err(_) => return None,
    };
    let session = analysis_session(overlays);
    let mut resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_session(session.clone());
    let module_root = module_root_for_file(&configuration, &path);
    if let Some(root) = module_root.as_deref() {
        resolver = with_module_tests_directory(resolver, root, &path);
    }
    let entry = session_program(&session, &path, source, program);
    let result = match module_root.as_deref().and_then(|root| module_path_for_file(root, &path)) {
        Some(module_path) => crate::modules::analyze_module_with_overlays_for_target(
            &resolver,
            &module_path,
            overlays,
            target,
        ),
        None if path.parent() == Some(configuration.source_root()) => {
            crate::modules::analyze_with_imports_with_overlays_for_target(
                &entry, &resolver, overlays, target,
            )
        }
        None if is_project_entry_with_imports(&path, program, configuration.project_root()) => {
            crate::modules::analyze_with_imports_with_overlays_for_target(
                &entry, &resolver, overlays, target,
            )
        }
        None => return None,
    };
    Some(PackageAnalysis {
        result: result.map(|_| ()),
        session,
        opened: path,
        project_root: configuration.project_root().to_owned(),
        module_roots: module_roots(&configuration),
    })
}

/// A file of a module's `tests` directory is analyzed as part of its module
/// together with the other files of that directory (ADR-0121).
fn with_module_tests_directory(
    resolver: ModuleResolver,
    root: &Path,
    path: &Path,
) -> ModuleResolver {
    let Some(directory) = path.parent() else { return resolver };
    if !directory.file_name().is_some_and(|name| name == "tests") {
        return resolver;
    }
    let Some(module) = directory.parent().and_then(|parent| parent.strip_prefix(root).ok()) else {
        return resolver;
    };
    if module.as_os_str().is_empty() {
        return resolver;
    }
    let files = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|file| file.extension().is_some_and(|extension| extension == "act"))
        .collect();
    resolver.with_module_tests(&path_components(module).join("::"), files)
}

fn module_root_for_file(configuration: &CompilerConfiguration, path: &Path) -> Option<PathBuf> {
    if path.starts_with(configuration.source_root()) {
        return Some(configuration.source_root().to_owned());
    }
    if let Some(root) = configuration.runtime_source_root()
        && path.starts_with(root)
    {
        return Some(root.to_owned());
    }
    configuration.dependency_roots().values().find(|root| path.starts_with(root)).cloned()
}

fn is_project_entry_with_imports(
    path: &Path,
    program: &crate::ast::Program,
    project_root: &Path,
) -> bool {
    path.starts_with(project_root)
        && !path.starts_with(project_root.join("tests"))
        && program
            .declarations
            .iter()
            .any(|declaration| matches!(declaration, crate::ast::TopLevelDecl::Import(_)))
}

fn module_path_for_file(source_root: &Path, file: &Path) -> Option<String> {
    file.strip_prefix(source_root).ok()?;
    let mut directory = file.parent()?;
    let mut module_path = None;
    while directory.starts_with(source_root) && directory != source_root {
        let name = directory.file_name()?.to_str()?;
        if directory.join(format!("{name}.act")).is_file() {
            let module = directory.strip_prefix(source_root).ok()?;
            module_path = Some(path_components(module).join("::"));
        }
        directory = directory.parent()?;
    }
    module_path
}

pub(super) fn path_components(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|component| component.as_os_str().to_str().map(str::to_owned))
        .collect()
}
