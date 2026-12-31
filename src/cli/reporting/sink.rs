use std::io::{self, IsTerminal};

use crate::cli::terminal_output::errln;
use crate::project::check::Finding;

use super::{ExplainHint, render_finding};

/// Prints each finding on stderr, colored when stderr is a terminal, and
/// records its code in the command's [`ExplainHint`].
pub(in crate::cli) struct TerminalSink<'a> {
    hint: &'a ExplainHint,
}

impl<'a> TerminalSink<'a> {
    pub(in crate::cli) fn new(hint: &'a ExplainHint) -> Self {
        Self { hint }
    }

    pub(in crate::cli) fn report(&mut self, finding: &Finding) {
        self.hint.print_finding(finding, || {
            errln!("{}", render_finding(finding, io::stderr().is_terminal()));
        });
    }

    /// Reports every finding, in order.
    pub(in crate::cli) fn report_all(&mut self, findings: &[Finding]) {
        for finding in findings {
            self.report(finding);
        }
    }
}
