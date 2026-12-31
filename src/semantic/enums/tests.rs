//! Unit tests of the pairing of written arguments and sub-patterns with payload slots.

use super::payload_slots::{slots_stood_for, slots_written_by_a_program};

const BOTH: [(&str, bool); 2] = [("0", false), ("1", true)];

/// REQ-TYPE-0057, REQ-TYPE-0058, REQ-CG-0056
#[test]
fn the_ones_without_a_name_stand_for_the_slots_that_hold_something() {
    assert_eq!(slots_stood_for([None], &BOTH), [Some(1)]);
    assert_eq!(slots_stood_for([None, None], &BOTH), [Some(1), None]);
    let three = [("a", true), ("b", false), ("c", true)];
    assert_eq!(slots_stood_for([None, None], &three), [Some(0), Some(2)]);
}

/// An instance names its slots, so a slot that holds nothing in the instance is still the one
/// that the verb wrote for.
/// REQ-CG-0057
#[test]
fn one_that_names_its_slot_stands_for_that_slot_whatever_it_holds() {
    let none = [("0", false), ("1", false)];
    assert_eq!(slots_stood_for([Some("1")], &none), [Some(1)]);
    assert_eq!(slots_stood_for([Some("1"), Some("0")], &BOTH), [Some(1), Some(0)]);
    assert_eq!(slots_stood_for([Some("2")], &BOTH), [None]);
}

/// REQ-TYPE-0057, REQ-TYPE-0058, REQ-DIAG-0031, REQ-DIAG-0032
#[test]
fn a_written_program_is_held_to_the_count_of_the_slots_that_hold_something() {
    assert_eq!(slots_written_by_a_program(&[None], &BOTH), Ok(vec![Some(1)]));
    // One for every slot: they stand for the slots one by one, the `Void` slot included.
    assert_eq!(slots_written_by_a_program(&[None, None], &BOTH), Ok(vec![Some(0), Some(1)]));
    assert_eq!(slots_written_by_a_program(&[], &BOTH), Err(1));
    assert_eq!(slots_written_by_a_program(&[None, None, None], &BOTH), Err(1));
}
