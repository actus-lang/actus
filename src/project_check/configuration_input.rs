use std::path::{Path, PathBuf};

use crate::configuration::{CompilerConfiguration, MissingLockfile};
use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticPhase};
use crate::lexer::SourceSpan;

use super::conformance_mode::ConformanceMode;
use super::finding::Finding;

/// Loads the configuration for the project of `input`, or of the current
/// directory. The error is the finding to report.
pub(crate) fn configuration_finding_for_input(
    input: Option<&str>,
    mode: ConformanceMode,
    missing_lockfile: MissingLockfile,
) -> Result<CompilerConfiguration, Finding> {
    let path = input.map_or_else(
        || std::env::current_dir().map_err(|error| current_directory_finding(&error)),
        |path| Ok(PathBuf::from(path)),
    )?;
    configuration_finding_for_path(&path, mode, missing_lockfile)
}

/// The finding of a current directory that cannot be read, so no project can
/// be found. It is about the environment and names no file: the configuration
/// cannot be loaded (`E1800`).
fn current_directory_finding(error: &std::io::Error) -> Finding {
    let diagnostic = Diagnostic::error(
        DiagnosticCode::STRICT_CONFIGURATION_FAILURE.as_str(),
        SourceSpan::new(0, 0),
        format!("cannot read current directory: {error}"),
    )
    .with_phase(DiagnosticPhase::Configuration);
    Finding::unlocated(None, diagnostic)
}

/// Loads the configuration of the manifest that governs `path`. A configuration
/// failure keeps its own code and place, in strict mode and outside it
/// (ADR-0041, ADR-0123). `missing_lockfile` decides what a missing `Actus.lock`
/// does (ADR-0009).
fn configuration_finding_for_path(
    path: &Path,
    mode: ConformanceMode,
    missing_lockfile: MissingLockfile,
) -> Result<CompilerConfiguration, Finding> {
    if mode.is_strict() {
        return CompilerConfiguration::from_input_path_strict_with_lockfile_policy(
            path,
            missing_lockfile,
        )
        .map_err(|error| Finding::from_configuration(error.finding()));
    }
    CompilerConfiguration::from_input_path_with_lockfile_policy(path, missing_lockfile)
        .map_err(|error| Finding::from_configuration(&error.finding()))
}

/// The entry file: the explicit input, or the project's default entry.
pub(crate) fn entry_path(configuration: &CompilerConfiguration, input: Option<&str>) -> PathBuf {
    input.map_or_else(|| configuration.default_entry_path(), PathBuf::from)
}

/// The outermost module that contains `file`, as a module path, or `None` when
/// the file is in no module directory of the source root.
pub(super) fn module_path_for_file(
    session: &crate::session::CompilationSession,
    source_root: &Path,
    file: &Path,
) -> Option<String> {
    // The outermost module that contains the file: a child module sees the
    // declarations of its ancestors (ADR-0110), so it is checked together with
    // them, as the language server does.
    let mut module = None;
    let mut directory = file.parent()?;
    while directory.starts_with(source_root) && directory != source_root {
        let name = directory.file_name()?.to_str()?;
        if session.source_exists(&directory.join(format!("{name}.act"))) {
            let relative = directory.strip_prefix(source_root).ok()?;
            let segments = relative
                .components()
                .map(|component| component.as_os_str().to_str())
                .collect::<Option<Vec<_>>>()?;
            module = Some(segments.join("::"));
        }
        directory = directory.parent()?;
    }
    module
}

/// Rejects a `meta test` verb in an entry file that is production source:
/// inside the source root and outside every `tests` directory (ADR-0121).
pub(crate) fn reject_production_tests(
    configuration: &CompilerConfiguration,
    file: &Path,
    program: &crate::ast::Program,
) -> Result<(), crate::modules::ModuleError> {
    let production = file.starts_with(configuration.source_root())
        && !file.starts_with(configuration.project_root().join("tests"))
        && !file.components().any(|component| component.as_os_str() == "tests");
    if production { crate::modules::reject_test_verbs(file, program, None) } else { Ok(()) }
}
