mod analysis;
mod compound_assignment;
mod control;
mod discarded_results;
mod index_assignment;
mod inferred_types;
mod owner_declarations;
mod step_types;
mod unused_results;

pub(crate) use unused_results::UnhandledCandidate;

use super::state::Analyzer;
use super::type_name_text_contains_float;

#[cfg(test)]
mod tests;
