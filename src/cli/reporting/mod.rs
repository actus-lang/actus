//! How the command line shows what a command found.
//!
//! A [`crate::project::check::Finding`] carries no terminal concern. This module
//! prints it as the single line the command line has always printed, colored
//! only when the stream is a terminal and the finding came from source text.

mod explain_hint;
mod rendering;
mod sink;

#[cfg(test)]
mod tests;

pub(in crate::cli) use explain_hint::ExplainHint;
pub(in crate::cli) use rendering::render_finding;
pub(in crate::cli) use sink::TerminalSink;
