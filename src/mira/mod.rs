//! MIRA, the typed mid-level IR (MIR) of Actus (ADR-0148, step M2).
//!
//! The source holds the sentence as it is written. MIRA holds the actions that the sentence means,
//! in the order in which they happen: a body is a graph whose statements and terminators are
//! actions, whose edges are the paths between them and whose locals are the participants.
//! REQ-CG-0097

mod action;
mod body;
mod building;
mod declarations;
mod ends;
mod holdings;
#[cfg(test)]
mod holdings_tests;
mod place;
mod printing;
mod validation;

#[cfg(test)]
mod tests;

pub use action::{
    Argument, BuiltValue, Constant, Origin, Rvalue, Source, Statement, StatementKind,
};
pub use action::{Operand, Parameter, TagArm, Terminator, TerminatorKind};
pub use body::{Block, BlockId, Body, Local, LocalId, LocalKind};
pub(crate) use building::assert_bodies_hold;
pub use building::{BuiltBody, MissingRecord, bodies_of};
pub use declarations::Declarations;
pub(crate) use ends::TypeEnds;
pub(crate) use place::contents;
pub use place::{Part, Place, Projection};
pub use validation::{BodyFault, BodyFaultKind, Site};
