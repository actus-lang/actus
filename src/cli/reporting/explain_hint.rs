//! The closing line of a failed report: it names `actus explain` once, for the
//! first code the report printed (ADR-0123).
//!
//! A command that reports diagnostics in human format (`check`, `build`, `run`
//! and `test`) creates one [`ExplainHint`] for its invocation and passes it to
//! everything that prints. A printer records the code of each diagnostic it
//! prints, from the diagnostic itself, and the command ends a failed run with
//! [`ExplainHint::print_if_failed`]. Machine-readable output, the language
//! server and `actus mcp` never create one.

use std::sync::Mutex;

use crate::cli::terminal_output::errln;
use crate::project::check::Finding;

/// The first code a report printed. Shared by reference between the threads
/// of one command: printing and recording happen under one lock, so the code
/// recorded first is the code printed first.
#[derive(Debug, Default)]
pub(in crate::cli) struct ExplainHint {
    first_code: Mutex<Option<String>>,
}

impl ExplainHint {
    /// Prints a finding's line with `print` and records its code, in one step.
    pub(in crate::cli) fn print_finding(&self, finding: &Finding, print: impl FnOnce()) {
        let mut first_code = self.lock();
        first_code.get_or_insert_with(|| finding.code().to_owned());
        print();
    }

    /// Records the code of a diagnostic that was printed.
    pub(in crate::cli) fn note_code(&self, code: &str) {
        self.lock().get_or_insert_with(|| code.to_owned());
    }

    /// Prints the line for the first code recorded when the command `status`
    /// is a failure. A command that failed without a code prints nothing.
    pub(in crate::cli) fn print_if_failed(&self, status: i32) {
        if status == 0 {
            return;
        }
        if let Some(code) = self.lock().as_deref() {
            errln!("For more information about an error, run `actus explain {code}`.");
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.first_code.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
