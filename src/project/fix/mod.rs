//! `actus fix` without a front end: the safe fixes of a whole program,
//! applied in rounds (ADR-0135).
//!
//! [`run_project_fix`] checks the project through [`crate::project::check`],
//! takes the safe fixes of the diagnostics, applies them to overlays and
//! checks again, until no safe fix is left. Only then are the changed sources
//! written, each once through a temporary file. How the outcome is shown is
//! the front end's concern: the command line prints it, and
//! [`FixOutcome::document`] builds the JSON `fix` document for machines.
//!
//! The module never prints and never reads standard input. It depends on
//! `project::check` and the diagnostics, and on neither `cli`, `lsp` nor `mcp`.

mod atomic_write;
mod candidates;
mod diff;
mod display_path;
mod document;
mod outcome;
mod round_plan;
mod rounds;
mod run;
mod source_scope;
mod texts;

#[cfg(test)]
mod tests;

pub(crate) use display_path::display_path;
pub(crate) use outcome::{FixOutcome, FixRequest, ListedFix};
pub(crate) use run::run_project_fix;
