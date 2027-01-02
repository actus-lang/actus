//! From the sentence to its actions: the bodies of a program that the analysis accepted. The
//! builder reads the program and the records of its nodes, and decides nothing that the analysis
//! has decided: what a node hands over, how a place takes it and what a call names are records.
//! REQ-CG-0105

mod actions;
mod bodies;
mod boxes;
#[cfg(test)]
mod boxes_tests;
mod calls;
#[cfg(test)]
mod calls_tests;
mod cases;
#[cfg(test)]
mod cases_tests;
mod choices;
#[cfg(test)]
mod choices_tests;
#[cfg(test)]
mod contracts_tests;
mod expressions;
#[cfg(test)]
mod leaving_tests;
mod loops;
#[cfg(test)]
mod loops_tests;
#[cfg(test)]
mod nested_arms_tests;
mod observed_choices;
#[cfg(test)]
mod observed_choices_tests;
mod operands;
mod outcomes;
#[cfg(test)]
mod outcomes_tests;
mod places;
mod releases;
#[cfg(test)]
mod releases_tests;
#[cfg(test)]
mod scalar_cases_tests;
mod scopes;
mod statements;
#[cfg(test)]
mod temporaries_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod views_tests;
#[cfg(test)]
mod waiting_tests;

pub(crate) use bodies::assert_bodies_hold;
pub use bodies::{BuiltBody, MissingRecord, bodies_of};
