use std::path::{Path, PathBuf};

use crate::configuration::{CompilerConfiguration, LoadPolicy};
use crate::session::{CompilationSession, SourceOverlays};

use super::configuration_input::{configuration_finding_for_input, entry_path};
use super::conformance_mode::ConformanceMode;
use super::finding::Finding;
use super::program_check::{check_input, read_failure_finding};
use super::request::{CheckOutcome, CheckRequest, SourceOverlay};

/// Checks the project of `request`: loads its configuration under the
/// `Require` lockfile policy, resolves the entry file, checks it with the
/// request's overlays in place of the files on disk and, in strict mode,
/// checks the package sources. Nothing is printed or written.
pub(crate) fn run_project_check(request: &CheckRequest) -> CheckOutcome {
    let mut findings = Vec::new();
    let (status, input) = check_request(request, &mut findings);
    CheckOutcome { status, input, strict: request.mode.is_strict(), findings }
}

fn check_request(request: &CheckRequest, findings: &mut Vec<Finding>) -> (i32, String) {
    let explicit_input = request.input.as_deref();
    let project = match load_project(
        explicit_input,
        request.mode,
        &request.policy,
        &request.overlays,
        findings,
    ) {
        Ok(project) => project,
        Err(input) => return (1, input),
    };
    let status = check_input(
        &project.configuration,
        &project.input_path,
        explicit_input.is_some(),
        request.mode,
        &project.session,
        findings,
    );
    (status, project.input_path.display().to_string())
}

/// A project that is ready to be read: its configuration, its entry file and
/// the session, with the overlays in place, that every read goes through.
pub(super) struct LoadedProject {
    pub(super) configuration: CompilerConfiguration,
    pub(super) input_path: PathBuf,
    pub(super) session: CompilationSession,
}

/// Loads the configuration of the project of `explicit_input` under the
/// `Require` lockfile policy, resolves the entry file and builds the session
/// with `overlays`. On failure the finding is pushed to `findings` and the
/// error is the input as the outcome names it.
pub(super) fn load_project(
    explicit_input: Option<&str>,
    mode: ConformanceMode,
    policy: &LoadPolicy,
    overlays: &[SourceOverlay],
    findings: &mut Vec<Finding>,
) -> Result<LoadedProject, String> {
    let configuration = match configuration_finding_for_input(explicit_input, mode, policy) {
        Ok(configuration) => configuration,
        Err(finding) => {
            findings.push(finding);
            return Err(explicit_input.map_or_else(project_directory, str::to_owned));
        }
    };
    let input_path = entry_path(&configuration, explicit_input);
    match session_with_overlays(overlays) {
        Ok(session) => Ok(LoadedProject { configuration, input_path, session }),
        Err((path, error)) => {
            findings.push(read_failure_finding(path, error));
            Err(input_path.display().to_string())
        }
    }
}

/// The compilation session of one check: each overlay is the text of its
/// file, and nothing is written to disk (ADR-0127). An overlay whose text
/// could not be obtained is a read failure of that file.
fn session_with_overlays(
    overlays: &[SourceOverlay],
) -> Result<CompilationSession, (&Path, &std::io::Error)> {
    if overlays.is_empty() {
        return Ok(CompilationSession::new());
    }
    let mut files = SourceOverlays::new();
    for overlay in overlays {
        match &overlay.content {
            Ok(text) => files.insert(&overlay.path, text.as_str()),
            Err(error) => return Err((&overlay.path, error)),
        }
    }
    Ok(CompilationSession::with_overlays(files))
}

fn project_directory() -> String {
    std::env::current_dir().map_or_else(|_| ".".to_owned(), |path| path.display().to_string())
}
