//! The analysis of one open document of a package, for the language server.
//!
//! The server analyzes a document the way `actus check <file>` does: the
//! same module plan, the same hierarchical scope validation (ADR-0110), the
//! same semantic analysis and the same backend checks, inside one compilation
//! session whose files are the open documents (ADR-0109). There is one path
//! for a package, so the server and the command line report the same
//! diagnostics for the same program (BUG-0181, BUG-0180).

use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::{Program, TopLevelDecl};
use crate::configuration::CompilerConfiguration;
use crate::modules::AnalyzedPlan;
use crate::session::{CompilationSession, SourceOverlays};
use crate::target::TargetSpec;

use super::configuration_input::module_path_for_file;
use super::finding::Finding;
use super::open_sources::OpenSources;
use super::program_check::{AnalysisUnit, analyze_unit};

/// A document analyzed as part of its package (REQ-DIAG-0014).
pub(crate) struct DocumentPackage {
    /// The session every file of the analysis was read and parsed through. Its
    /// source map places a failure on the file that holds it.
    pub(crate) session: CompilationSession,
    pub(crate) project_root: PathBuf,
    /// The roots whose directories are modules: the package, the runtime and
    /// the dependencies.
    pub(crate) module_roots: Vec<PathBuf>,
    /// The analyzed plan, or the findings `actus check` reports for the input.
    pub(crate) outcome: Result<AnalyzedPlan, Vec<Finding>>,
}

/// Analyzes the document `path` (REQ-DIAG-0014), whose parsed form is `program`, as part of its
/// package, with `overlays` as the text of the open files. `None` when the
/// document is not part of a package: it is then analyzed on its own.
///
/// A file of a module is analyzed as the module is, together with the files
/// of its directory and the modules it imports; the entry file of a package
/// and a file of the project's `tests` directory are analyzed as entry files.
pub(crate) fn analyze_document_package(
    path: &Path,
    program: &Program,
    overlays: &OpenSources,
    target: &TargetSpec,
) -> Option<DocumentPackage> {
    let session = overlay_session(overlays);
    let configuration = match CompilerConfiguration::from_input_path_with_lockfile_policy(
        path,
        overlays.policy(),
    ) {
        Ok(configuration) => configuration,
        Err(error) => return Some(configuration_failure(path, &error, session)),
    };
    let module_roots = module_roots(&configuration);
    let package = |outcome| DocumentPackage {
        session: session.clone(),
        project_root: configuration.project_root().to_owned(),
        module_roots: module_roots.clone(),
        outcome,
    };
    if is_syntax_fixture(&configuration, path) {
        return Some(package(Ok(AnalyzedPlan { programs: Vec::new() })));
    }
    let module_root = module_roots.iter().find(|root| path.starts_with(root));
    let module_path = module_root.and_then(|root| module_path_for_file(&session, root, path));
    if module_path.is_none() && !is_entry_file(&configuration, path, program) {
        return None;
    }
    let unit = AnalysisUnit {
        configuration: &configuration,
        input_path: path,
        module_path: module_path.as_deref(),
        target,
        module_tests: module_root.and_then(|root| module_tests_directory(root, path)),
    };
    let mut findings = Vec::new();
    let outcome = analyze_unit(&unit, &session, &mut findings).ok_or(findings);
    Some(package(outcome))
}

/// A document whose manifest or lockfile does not load: its package has no plan,
/// and the failure is the finding of the analysis, which names the file that holds
/// it (`Actus.toml` or `Actus.lock`). The document itself is not analyzed, because
/// without its dependencies every import would fail and say nothing new.
///
/// REQ-DIAG-0016
fn configuration_failure(
    path: &Path,
    error: &crate::configuration::ConfigurationError,
    session: CompilationSession,
) -> DocumentPackage {
    let finding = Finding::from_configuration(&error.finding());
    let project_root = error
        .finding()
        .manifest()
        .and_then(Path::parent)
        .or_else(|| path.parent())
        .map(Path::to_owned)
        .unwrap_or_default();
    DocumentPackage { session, project_root, module_roots: Vec::new(), outcome: Err(vec![finding]) }
}

/// The compilation session of one analysis: the open documents are the text of
/// their files, like the overlays of `actus check` (ADR-0127).
fn overlay_session(overlays: &OpenSources) -> CompilationSession {
    let mut files = SourceOverlays::new();
    for (path, text) in overlays.iter() {
        files.insert(path, text.as_str());
    }
    CompilationSession::with_overlays(files)
}

fn module_roots(configuration: &CompilerConfiguration) -> Vec<PathBuf> {
    let mut roots = vec![configuration.source_root().to_owned()];
    roots.extend(configuration.runtime_source_root().map(Path::to_owned));
    roots.extend(configuration.dependency_roots().values().cloned());
    roots
}

/// The fixtures of the formatter and the parser are syntax inputs, not
/// programs: they have nothing to analyze beyond their syntax.
fn is_syntax_fixture(configuration: &CompilerConfiguration, path: &Path) -> bool {
    ["tests/fixtures/formatter", "tests/fixtures/parser"]
        .iter()
        .any(|root| path.starts_with(configuration.project_root().join(root)))
}

/// Whether `path` is analyzed as an entry file: a file directly in the source
/// root, a file of the project's `tests` directory, or a file of the project
/// that imports modules.
fn is_entry_file(configuration: &CompilerConfiguration, path: &Path, program: &Program) -> bool {
    let project_root = configuration.project_root();
    if path.parent() == Some(configuration.source_root()) {
        return true;
    }
    if path.starts_with(project_root.join("tests")) {
        return true;
    }
    path.starts_with(project_root)
        && program
            .declarations
            .iter()
            .any(|declaration| matches!(declaration, TopLevelDecl::Import(_)))
}

/// A file of a module's `tests` directory is analyzed as part of its module
/// together with the other files of that directory (ADR-0121): the module's
/// path and the files of the directory.
fn module_tests_directory(root: &Path, path: &Path) -> Option<(String, Vec<PathBuf>)> {
    let directory = path.parent()?;
    if !directory.file_name().is_some_and(|name| name == "tests") {
        return None;
    }
    let module = directory.parent()?.strip_prefix(root).ok()?;
    if module.as_os_str().is_empty() {
        return None;
    }
    let files = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|file| file.extension().is_some_and(|extension| extension == "act"))
        .collect();
    let segments: Vec<String> = module
        .components()
        .filter_map(|component| component.as_os_str().to_str().map(str::to_owned))
        .collect();
    Some((segments.join("::"), files))
}
