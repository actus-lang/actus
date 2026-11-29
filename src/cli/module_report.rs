//! Prints a module failure at the file that is at fault.
//!
//! The findings themselves are built by `crate::project_check`; this module
//! only puts them on the terminal.

use std::path::Path;

use crate::modules::ModuleError;
use crate::project_check::{file_failure_finding, module_failure_finding};
use crate::session::CompilationSession;

use super::reporting::{TerminalSink, render_finding};

/// The line to print for a failure about a whole module file, or `None` when
/// the failure has a source location of its own.
pub(super) fn file_failure_line(
    session: &CompilationSession,
    fallback_path: &Path,
    error: &ModuleError,
) -> Option<String> {
    file_failure_finding(session, fallback_path, error)
        .map(|finding| render_finding(&finding, false))
}

/// Prints a module failure on the terminal.
pub(super) fn report_module_failure(
    session: &CompilationSession,
    fallback_path: &Path,
    fallback_source: &str,
    error: &ModuleError,
) {
    TerminalSink.report(&module_failure_finding(
        session,
        fallback_path,
        Some(fallback_source),
        error,
        &[],
    ));
}
