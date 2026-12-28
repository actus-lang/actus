//! What every node of a program hands over (ADR-0148, step M1,
//! REQ-CG-0050 to REQ-CG-0055): the records, one per node and written once,
//! the recording that the analysis does while it judges an owner, and the
//! check of the records against the nodes.

#[cfg(test)]
mod agreement_tests;
mod answers;
#[cfg(test)]
mod answers_tests;
mod faults;
mod forms;
#[cfg(test)]
mod forms_tests;
mod joined_arms;
#[cfg(test)]
mod joined_tests;
#[cfg(test)]
mod judged_tests;
mod literals;
mod places;
mod recording;
mod table;
#[cfg(test)]
mod tests;

pub use faults::{Agreement, TypeFault, TypeFaultKind};
pub(in crate::semantic) use faults::{Arms, body_ends, is_judged};
pub(in crate::semantic) use forms::Handed;
pub(in crate::semantic) use joined_arms::agreed_yield;
pub(in crate::semantic) use literals::write_literal_types;
pub(crate) use recording::Recording;
pub(in crate::semantic) use recording::handed_value;
pub use table::{BodyTypes, NodeYield, ProgramTypes};
