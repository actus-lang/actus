//! The ownership history of the semantic model (ADR-0128): for each binding,
//! the ordered events that change its ownership or access state.
//!
//! The analyzer records the history and never reads it. Recording goes
//! through the setters of [`SemanticModel`](super::SemanticModel), which are
//! the only code that writes the state of a binding.

mod event;
mod recording;
mod replay;

pub use event::{OwnershipCause, OwnershipEvent, OwnershipEventKind, OwnershipHistory};
pub(super) use recording::{Transition, end_of, start_of};
pub use replay::{HistoryDisagreement, PlaceState, state_at};

#[cfg(test)]
mod tests;
