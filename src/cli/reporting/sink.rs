use std::io::{self, IsTerminal};

use crate::cli::terminal_output::{errln, outln};

use super::Finding;

/// Where a command reports its findings.
pub(in crate::cli) trait FindingSink {
    fn report(&mut self, finding: Finding);

    /// Reports that the command succeeded, with the line a person reads. A
    /// machine-readable sink has no line for it.
    fn report_success(&mut self, _line: String) {}

    /// Reports every finding, in order.
    fn report_all(&mut self, findings: Vec<Finding>) {
        for finding in findings {
            self.report(finding);
        }
    }
}

/// Prints each finding on stderr, colored when stderr is a terminal.
pub(in crate::cli) struct TerminalSink;

impl FindingSink for TerminalSink {
    fn report(&mut self, finding: Finding) {
        errln!("{}", finding.render(io::stderr().is_terminal()));
    }

    fn report_success(&mut self, line: String) {
        outln!("{line}");
    }
}

/// Collects the findings instead of printing them.
impl FindingSink for Vec<Finding> {
    fn report(&mut self, finding: Finding) {
        self.push(finding);
    }
}
