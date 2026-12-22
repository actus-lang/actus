//! What every node of a program hands over (ADR-0148, step M1,
//! REQ-CG-0050 to REQ-CG-0054): the records, one per node and written once,
//! and the check of the records against the nodes.

#[cfg(test)]
mod agreement_tests;
mod faults;
mod table;
#[cfg(test)]
mod tests;

pub use faults::{Agreement, TypeFault, TypeFaultKind};
pub use table::{BodyTypes, NodeYield, ProgramTypes};
