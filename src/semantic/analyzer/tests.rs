//! Unit tests of the states that a conditional and a loop keep of the bindings of their verb.

use super::Analyzer;
use crate::ast::Role;
use crate::lexer::SourceSpan;
use crate::semantic::OwnershipCause;
use crate::semantic::history::{OwnershipEventKind, Transition};
use crate::semantic::state::{AccessState, OwnershipState};

const SPAN: SourceSpan = SourceSpan { start: 0, end: 1 };

/// An analysis that judged a verb with the binding `before` and now judges one with `first` and
/// `second`.
fn second_verb() -> Analyzer {
    let mut analyzer = Analyzer::default();
    for verb in [&["before"][..], &["first", "second"]] {
        analyzer.first_binding = analyzer.model.bindings.len();
        analyzer.enter_scope(SPAN);
        for name in verb {
            analyzer.bind(Role::Erg, (*name).to_owned(), SPAN).expect("the name is free");
        }
    }
    analyzer
}

/// REQ-OWN-0085
#[test]
fn the_states_are_those_of_the_verb_that_is_judged() {
    let analyzer = second_verb();
    let states = analyzer.snapshot_binding_states();
    assert_eq!(states.iter().map(|(index, _)| index).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(states.end(), 3);
    let earlier = analyzer.snapshot_binding_prefix(2);
    assert_eq!(earlier.iter().map(|(index, _)| index).collect::<Vec<_>>(), [1]);
}

/// REQ-OWN-0010
#[test]
fn a_restore_gives_each_binding_the_state_that_was_kept_for_it() {
    let mut analyzer = second_verb();
    analyzer.model.bindings[2].ownership = OwnershipState::Dropped;
    let states = analyzer.snapshot_binding_states();
    analyzer.model.bindings[1].ownership = OwnershipState::Moved;
    let restored = Transition::new(OwnershipEventKind::Restored, OwnershipCause::Guard, SPAN);
    analyzer.restore_binding_states(&states, &restored);
    assert_eq!(states[1], (OwnershipState::Active, AccessState::Mutable));
    let ownership = analyzer.model.bindings.iter().map(|binding| binding.ownership.clone());
    assert_eq!(
        ownership.collect::<Vec<_>>(),
        [OwnershipState::Active, OwnershipState::Active, OwnershipState::Dropped]
    );
}
