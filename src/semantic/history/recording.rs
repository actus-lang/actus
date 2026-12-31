//! The setters through which the analyzer changes the ownership or access
//! state of a binding. Each setter writes the state and records the event
//! that explains it, so a state change without an event cannot be written
//! outside this file. A change of ownership or of access goes through the
//! setters of the analyzer, which also judge it against the `case` guard being
//! analysed.

use crate::lexer::SourceSpan;
use crate::semantic::analyzer::{Analyzer, Ended};
use crate::semantic::model::SemanticModel;
use crate::semantic::state::{AccessState, OwnershipState};

use super::event::{OwnershipCause, OwnershipEvent, OwnershipEventKind};

/// Why and where a state changes: the part of an event that the setter does
/// not know.
#[derive(Clone, Debug)]
pub(in crate::semantic) struct Transition {
    pub(in crate::semantic) kind: OwnershipEventKind,
    pub(in crate::semantic) cause: OwnershipCause,
    pub(in crate::semantic) span: SourceSpan,
}

impl Transition {
    pub(in crate::semantic) fn moved(cause: OwnershipCause, span: SourceSpan) -> Self {
        Self::new(OwnershipEventKind::Moved, cause, span)
    }

    pub(in crate::semantic) fn new(
        kind: OwnershipEventKind,
        cause: OwnershipCause,
        span: SourceSpan,
    ) -> Self {
        Self { kind, cause, span }
    }
}

/// The empty span at the start of `span`: where a branch or an arm begins.
pub(in crate::semantic) fn start_of(span: SourceSpan) -> SourceSpan {
    SourceSpan::new(span.start, span.start)
}

/// The empty span at the end of `span`: where a scope or a construct ends.
pub(in crate::semantic) fn end_of(span: SourceSpan) -> SourceSpan {
    SourceSpan::new(span.end, span.end)
}

impl Analyzer {
    /// Sets the ownership state of the binding `index` and records the event.
    /// Every change of ownership that the analysis makes goes through here.
    /// REQ-OWN-0073: each ownership change is recorded as an event of the binding.
    /// REQ-OWN-0011: a `case` guard that is being analysed is told of the change, because a
    /// guard only observes the participants held outside it.
    /// REQ-VIEW-0107: what is handed over in a loop is judged against the views that an earlier
    /// turn left in a place outside it.
    pub(in crate::semantic) fn record_ownership(
        &mut self,
        index: usize,
        ownership: OwnershipState,
        transition: Transition,
    ) {
        self.note_guard_ownership(index, &transition);
        if transition.kind == OwnershipEventKind::Moved {
            for path in handed_over(&self.model.bindings[index].ownership, &ownership) {
                self.end_carried(&Ended::HandedOver { owner: index, path }, transition.span);
            }
        }
        self.model.record_ownership(index, ownership, transition);
    }

    /// Sets the access state of the binding `index` and records the event. Every change of
    /// access that the analysis makes goes through here.
    /// REQ-OWN-0073: each access change is recorded as an event of the binding.
    /// REQ-OWN-0011: a `case` guard that is being analysed is told of the change, because an
    /// `ins` loan of a participant held outside the guard changes it.
    pub(in crate::semantic) fn record_access(
        &mut self,
        index: usize,
        access: AccessState,
        transition: Transition,
    ) {
        self.note_guard_access(index, &transition);
        self.model.record_access(index, access, transition);
    }
}

/// The parts that leave a binding when its state changes from `before` to `after`, by their paths
/// of fields: the empty path for the whole value.
fn handed_over(before: &OwnershipState, after: &OwnershipState) -> Vec<String> {
    match (before, after) {
        (
            OwnershipState::PartiallyMoved { fields: before },
            OwnershipState::PartiallyMoved { fields: after },
        ) => after.iter().filter(|path| !before.contains(path)).cloned().collect(),
        (_, OwnershipState::PartiallyMoved { fields }) => fields.clone(),
        _ => vec![String::new()],
    }
}

impl SemanticModel {
    /// Sets the ownership state of the binding `index` and records the event.
    fn record_ownership(
        &mut self,
        index: usize,
        ownership: OwnershipState,
        transition: Transition,
    ) {
        self.bindings[index].ownership = ownership;
        self.push_event(index, transition);
    }

    /// Sets the access state of the binding `index` and records the event.
    fn record_access(&mut self, index: usize, access: AccessState, transition: Transition) {
        self.bindings[index].access = access;
        self.push_event(index, transition);
    }

    /// Sets both states of the binding `index` to `(ownership, access)` and
    /// records one event, unless the binding already is in that state: a
    /// restore or a join touches every binding, and only the ones it changes
    /// have anything to record.
    pub(in crate::semantic) fn record_states(
        &mut self,
        index: usize,
        (ownership, access): (&OwnershipState, &AccessState),
        transition: &Transition,
    ) {
        let binding = &mut self.bindings[index];
        if binding.ownership == *ownership && binding.access == *access {
            return;
        }
        binding.ownership = ownership.clone();
        binding.access = access.clone();
        self.push_event(index, transition.clone());
    }

    /// REQ-OWN-0075: the history is only written; the analysis never reads it.
    fn push_event(&mut self, index: usize, transition: Transition) {
        let binding = &self.bindings[index];
        let event = OwnershipEvent {
            kind: transition.kind,
            span: transition.span,
            ownership_after: binding.ownership.clone(),
            access_after: binding.access.clone(),
            cause: transition.cause,
        };
        self.history.push(index, event);
    }
}
