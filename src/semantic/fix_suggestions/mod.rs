//! Fixes for semantic errors, computed after the fact.
//!
//! Every function here is pure: it reads the error, the programs the error
//! came from and the text of the error's file, and returns plain data. No
//! state is kept between calls, so a command line check, a language server and
//! a test get the same answer for the same input.

mod argument_role;
mod arm_removal;
mod console_calls;
mod declarations;
mod dotted_calls;
mod ins_local_calls;
mod renames;
mod source_tokens;
mod suggestion;
mod unhandled_results;

pub(crate) use suggestion::{SuggestedFix, SuggestionApplicability, suggest_semantic_fixes};

#[cfg(test)]
mod tests;
