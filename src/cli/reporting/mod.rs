//! What a command reports and where it goes.
//!
//! A command that fails reports [`Finding`]s into a [`FindingSink`] instead of
//! writing to the terminal itself. The terminal sink prints each finding as the
//! single line the command line has always printed; a machine-readable sink
//! collects them instead (ADR-0127). This is a command-line concern: the
//! diagnostics themselves stay in `crate::diagnostics`.

mod finding;
mod json_sink;
mod sink;

#[cfg(test)]
mod tests;

pub(in crate::cli) use finding::{ColorPolicy, Finding};
pub(in crate::cli) use json_sink::JsonSink;
pub(in crate::cli) use sink::{FindingSink, TerminalSink};
