//! The states of the bindings of one verb at one point of a path through it.
//!
//! The model keeps the bindings of the whole program. The ones of the verbs that were judged before
//! are final: no scope that is open names them. A conditional and a loop therefore keep, compare
//! and give back the states of the bindings of their own verb only.

use std::ops::Index;

use crate::semantic::history::Transition;
use crate::semantic::model::Binding;
use crate::semantic::state::{AccessState, OwnershipState};

use super::Analyzer;

/// The ownership and access state of one binding.
pub(in crate::semantic) type BranchState = (OwnershipState, AccessState);

/// A state for each binding that the verb being judged declared up to one point, by the index that
/// the binding has in the model.
#[derive(Clone, Debug)]
pub(in crate::semantic) struct BindingStates<State> {
    first: usize,
    states: Vec<State>,
}

impl<State> BindingStates<State> {
    /// Each binding with its state, in the order of the declarations.
    pub(in crate::semantic) fn iter(&self) -> impl Iterator<Item = (usize, &State)> {
        (self.first..).zip(&self.states)
    }

    /// The index after the last of the bindings.
    pub(in crate::semantic) fn end(&self) -> usize {
        self.first + self.states.len()
    }

    /// The same bindings, each with the state that `state` gives for it.
    pub(in crate::semantic) fn map<Mapped>(
        &self,
        mut state: impl FnMut(usize, &State) -> Mapped,
    ) -> BindingStates<Mapped> {
        let states = self.iter().map(|(index, before)| state(index, before)).collect();
        BindingStates { first: self.first, states }
    }
}

impl<State> Index<usize> for BindingStates<State> {
    type Output = State;

    fn index(&self, binding: usize) -> &State {
        &self.states[binding - self.first]
    }
}

impl Analyzer {
    /// What `state` says of each binding of the verb being judged that was declared before the
    /// binding `end`.
    pub(in crate::semantic) fn states_before<State>(
        &self,
        end: usize,
        state: impl FnMut(&Binding) -> State,
    ) -> BindingStates<State> {
        let first = self.first_binding;
        BindingStates { first, states: self.model.bindings[first..end].iter().map(state).collect() }
    }

    /// The states of the bindings that the verb being judged declared until now.
    pub(in crate::semantic) fn snapshot_binding_states(&self) -> BindingStates<BranchState> {
        self.snapshot_binding_prefix(self.model.bindings.len())
    }

    /// The states of the bindings that the verb being judged declared before the binding `end`.
    pub(in crate::semantic) fn snapshot_binding_prefix(
        &self,
        end: usize,
    ) -> BindingStates<BranchState> {
        self.states_before(end, |binding| (binding.ownership.clone(), binding.access.clone()))
    }

    pub(in crate::semantic) fn restore_binding_states(
        &mut self,
        snapshot: &BindingStates<BranchState>,
        transition: &Transition,
    ) {
        for (index, (ownership, access)) in snapshot.iter() {
            self.model.record_states(index, (ownership, access), transition);
        }
    }
}
