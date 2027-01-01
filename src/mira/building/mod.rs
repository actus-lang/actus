//! From the sentence to its actions: the bodies of a program that the analysis accepted. The
//! builder reads the program and the records of its nodes, and decides nothing that the analysis
//! has decided: what a node hands over, how a place takes it and what a call names are records.
//! REQ-CG-0105

mod actions;
mod bodies;
mod calls;
#[cfg(test)]
mod calls_tests;
mod declarations;
mod expressions;
mod operands;
mod places;
mod scopes;
mod statements;
#[cfg(test)]
mod tests;

pub use bodies::{BuiltBody, Unbuilt, bodies_of};
