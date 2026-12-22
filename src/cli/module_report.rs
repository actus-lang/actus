//! Prints a module failure at the file that is at fault.
//!
//! The findings themselves are built by `crate::project::check`; this module
//! only puts them on the terminal.

use std::path::Path;

use crate::modules::ModuleError;
use crate::project::check::module_failure_finding;
use crate::session::CompilationSession;

use super::reporting::{ExplainHint, TerminalSink};

/// Prints a module failure on the terminal.
pub(super) fn report_module_failure(
    hint: &ExplainHint,
    session: &CompilationSession,
    fallback_path: &Path,
    fallback_source: &str,
    error: &ModuleError,
) {
    TerminalSink::new(hint).report(&module_failure_finding(
        session,
        fallback_path,
        Some(fallback_source),
        error,
        &[],
    ));
}
