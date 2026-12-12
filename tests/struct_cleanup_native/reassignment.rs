//! An assignment to a binding whose value was moved or dropped gives it a new
//! value and releases nothing (ADR-0132, ADR-0125). The new value is released
//! once, later: by the next assignment, a move, a `drop` or the end of the
//! scope. `Tracker` prints its id when it is released, so the output order
//! shows each value exactly once.

use super::harness::check;

/// REQ-OWN-0049, REQ-CLEAN-0055
#[test]
fn an_assignment_after_a_dat_move_releases_the_old_value_once_and_the_new_one_at_scope_end() {
    check(
        "reassign-after-move",
        "erg t: Tracker = Tracker { id: 1, }; sink_tracker(t: dat t); \
t = Tracker { id: 2, }; println(int: 9);",
        "1\n9\n2\n",
    );
}

/// REQ-OWN-0049, REQ-CLEAN-0055
#[test]
fn an_assignment_after_a_drop_releases_the_old_value_once_and_the_new_one_at_scope_end() {
    check(
        "reassign-after-drop",
        "erg t: Tracker = Tracker { id: 1, }; drop(t); t = Tracker { id: 2, }; println(int: 9);",
        "1\n9\n2\n",
    );
}

/// REQ-CLEAN-0055
#[test]
fn a_revived_binding_is_released_by_the_next_assignment() {
    check(
        "reassign-twice",
        "erg t: Tracker = Tracker { id: 1, }; drop(t); t = Tracker { id: 2, }; println(int: 8); \
t = Tracker { id: 3, }; println(int: 9);",
        "1\n8\n2\n9\n3\n",
    );
}

/// REQ-OWN-0049, REQ-OWN-0050, REQ-CLEAN-0055
#[test]
fn a_loop_that_moves_and_assigns_again_releases_every_value_once() {
    check(
        "reassign-in-loop",
        "erg t: Tracker = Tracker { id: 0, }; \
for erg i in 1..4 { sink_tracker(t: dat t); t = Tracker { id: i, }; } println(int: 9);",
        "0\n1\n2\n9\n3\n",
    );
}

/// REQ-OWN-0050, REQ-CLEAN-0055
#[test]
fn a_binding_assigned_on_the_path_that_moved_it_is_released_once_on_each_path() {
    for (label, condition, expected) in
        [("join-moved", "true", "1\n9\n2\n"), ("join-kept", "false", "9\n1\n")]
    {
        check(
            label,
            &format!(
                "erg t: Tracker = Tracker {{ id: 1, }}; \
if {condition} {{ sink_tracker(t: dat t); t = Tracker {{ id: 2, }}; }} println(int: 9);"
            ),
            expected,
        );
    }
}

/// REQ-OWN-0049, REQ-CLEAN-0055
#[test]
fn a_buffer_assigned_after_a_move_or_a_drop_neither_leaks_nor_is_freed_twice() {
    check(
        "reassign-buffer",
        "erg b: Buffer = Buffer[1]; erg g: Buffer = grow(b: dat b); b = Buffer[2]; drop(g); \
drop(b); b = Buffer[3]; \
for erg i in 0..3 { drop(b); b = Buffer[4]; } println(int: 9);",
        "9\n",
    );
}

/// A `for` loop whose body always leaves may run no turn.
///
/// REQ-OWN-0014, REQ-OWN-0104
#[test]
fn a_value_that_no_turn_gave_is_not_released() {
    for (label, turns, expected) in [("no-turn", "0", "1\n9\n"), ("one-turn", "2", "1\n5\n")] {
        check(
            label,
            &format!(
                "erg t: Tracker = Tracker {{ id: 1, }}; sink_tracker(t: dat t); erg n = {turns}; \
for erg i in 0..n {{ t = Tracker {{ id: 5, }}; return 5; }} println(int: 9);"
            ),
            expected,
        );
    }
}
