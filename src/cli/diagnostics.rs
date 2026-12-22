use std::path::Path;

use crate::diagnostics::Diagnostic;
use crate::project::check::{file_findings, frontend_findings, unlocated_finding};
use crate::session::FrontendError;
use crate::session::SharedSourceMap;

use super::reporting::{ExplainHint, TerminalSink};

/// Prints the diagnostics of one source file on the terminal, sorted.
pub(super) fn report_diagnostics(
    hint: &ExplainHint,
    path: &Path,
    source: &str,
    diagnostics: Vec<Diagnostic>,
) {
    TerminalSink::new(hint).report_all(&file_findings(path, source, diagnostics));
}

/// Prints a diagnostic about a whole file, which has no line and column.
pub(super) fn report_unlocated_diagnostic(hint: &ExplainHint, diagnostic: &Diagnostic) {
    TerminalSink::new(hint).report(&unlocated_finding(diagnostic.clone()));
}

/// Prints the findings of a lexing or parsing failure of `path`.
pub(super) fn report_frontend_error(
    hint: &ExplainHint,
    source_map: &SharedSourceMap,
    path: &Path,
    source: &str,
    error: &FrontendError,
) {
    TerminalSink::new(hint).report_all(&frontend_findings(source_map, path, source, error));
}
