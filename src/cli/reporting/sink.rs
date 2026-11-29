use std::io::{self, IsTerminal};

use crate::cli::terminal_output::errln;
use crate::project_check::Finding;

use super::render_finding;

/// Prints each finding on stderr, colored when stderr is a terminal.
pub(in crate::cli) struct TerminalSink;

impl TerminalSink {
    pub(in crate::cli) fn report(&mut self, finding: &Finding) {
        errln!("{}", render_finding(finding, io::stderr().is_terminal()));
    }

    /// Reports every finding, in order.
    pub(in crate::cli) fn report_all(&mut self, findings: &[Finding]) {
        for finding in findings {
            self.report(finding);
        }
    }
}
