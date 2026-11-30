//! Reading the history: the state of a binding at a place, and the check
//! that the history agrees with the model.

use crate::lexer::SourceSpan;
use crate::semantic::model::SemanticModel;
use crate::semantic::state::{AccessState, OwnershipState};

use super::event::{OwnershipEvent, OwnershipHistory};

/// The state of a binding at a place, and the event that put it there.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlaceState<'a> {
    pub ownership: OwnershipState,
    pub access: AccessState,
    /// The last event at or before the place; `None` before the first event,
    /// where the binding has the state of its declaration.
    pub event: Option<&'a OwnershipEvent>,
}

impl PlaceState<'_> {
    /// The state a binding has when it is declared.
    fn declared() -> Self {
        Self { ownership: OwnershipState::Active, access: AccessState::Mutable, event: None }
    }
}

/// The state after the last of `events` whose span starts at or before
/// `position` (ADR-0128). A restore starts each branch of an `if`, each arm
/// of a `case`, so the last such event before a place inside a branch belongs
/// to the path of that branch.
/// REQ-OWN-0077: a binding has the state of its declaration before its first event.
pub fn state_at(events: &[OwnershipEvent], position: usize) -> PlaceState<'_> {
    match events.iter().rev().find(|event| event.span.start <= position) {
        Some(event) => PlaceState {
            ownership: event.ownership_after.clone(),
            access: event.access_after.clone(),
            event: Some(event),
        },
        None => PlaceState::declared(),
    }
}

impl OwnershipHistory {
    /// The state of `binding` at the byte `position`.
    pub fn state_at(&self, binding: usize, position: usize) -> PlaceState<'_> {
        state_at(self.events(binding), position)
    }
}

/// A binding whose replayed history ends in another state than the model
/// records for it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryDisagreement {
    pub binding: usize,
    pub name: String,
    pub span: SourceSpan,
    pub replayed: (OwnershipState, AccessState),
    pub recorded: (OwnershipState, AccessState),
}

impl HistoryDisagreement {
    /// The message of the debug assertion, naming the binding and both states.
    pub fn describe(&self) -> String {
        format!(
            "binding `{}` (index {}, bytes {}..{}): the history replays to {:?} / {:?}, \
             the model records {:?} / {:?}",
            self.name,
            self.binding,
            self.span.start,
            self.span.end,
            self.replayed.0,
            self.replayed.1,
            self.recorded.0,
            self.recorded.1,
        )
    }
}

impl SemanticModel {
    /// Panics when the history disagrees with the model: a state change was
    /// written without its event (ADR-0128). Debug builds run it at the end
    /// of every analysis.
    #[cfg(debug_assertions)]
    pub(in crate::semantic) fn assert_history_agrees(&self) {
        let disagreements = self.history_disagreements();
        assert!(
            disagreements.is_empty(),
            "ownership history disagrees with the semantic model:\n{}",
            disagreements.iter().map(HistoryDisagreement::describe).collect::<Vec<_>>().join("\n"),
        );
    }

    /// Replays the history of every binding from its declaration state and
    /// compares the final replayed state with the state the model records.
    /// An event holds the state after it, so the replay ends in the state of
    /// the last event.
    /// REQ-OWN-0076: the replayed history ends in the state the model records.
    pub fn history_disagreements(&self) -> Vec<HistoryDisagreement> {
        let mut disagreements = Vec::new();
        for (index, binding) in self.bindings.iter().enumerate() {
            let replayed = state_at(self.history.events(index), usize::MAX);
            if replayed.ownership != binding.ownership || replayed.access != binding.access {
                disagreements.push(HistoryDisagreement {
                    binding: index,
                    name: binding.name.clone(),
                    span: binding.span,
                    replayed: (replayed.ownership, replayed.access),
                    recorded: (binding.ownership.clone(), binding.access.clone()),
                });
            }
        }
        disagreements
    }
}
