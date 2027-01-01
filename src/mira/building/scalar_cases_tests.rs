//! The bodies that a `case` over a number or a `Bool` means, by their text.

use super::tests::bodies_named;

/// REQ-CG-0109
#[test]
fn a_number_is_compared_with_one_pattern_after_another() {
    let source = r#"
verb code(erg n: Int) -> Int {
    return case n { 0 => 5, -1 => 6, 3 if n > 4 => 7, 3 => 8, _ => 9, };
}
"#;
    let expected = r#"
body code
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, Bool
    _3: temporary, Bool
block 0:
    storage _2
    _2 = _1 == 0: Int    # of a choice
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    _0 = 5: Int
    no storage _2    # of the end of a scope
    return
block 2:
    _2 = _1 == -1: Int    # of a choice
    if _2 go to block 3, otherwise block 4    # of a choice
block 3:
    _0 = 6: Int
    no storage _2    # of the end of a scope
    return
block 4:
    _2 = _1 == 3: Int    # of a choice
    if _2 go to block 5, otherwise block 6    # of a choice
block 5:
    storage _3
    _3 = _1 > 4: Int
    if _3 go to block 7, otherwise block 8    # of a choice
block 6:
    _0 = 9: Int
    no storage _2    # of the end of a scope
    return
block 7:
    no storage _3    # of the end of a scope
    _0 = 7: Int
    no storage _2    # of the end of a scope
    return
block 8:
    no storage _3    # of the end of a scope
    go to block 9    # of a choice
block 9:
    _0 = 8: Int
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["code"], source), expected.trim_start());
}

/// REQ-CG-0109
#[test]
fn a_bool_decides_between_two_arms() {
    let source = r#"
verb code(erg ready: Bool, erg n: Int) -> Int {
    return case ready { true if n > 2 => 1, false => 2, true => 3, };
}
"#;
    let expected = r#"
body code
    _0: result, Int
    _1: parameter ready, Bool
    _2: parameter n, Int
    _3: temporary, Bool
block 0:
    if _1 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _3
    _3 = _2 > 2: Int
    if _3 go to block 3, otherwise block 4    # of a choice
block 2:
    _0 = 2: Int
    return
block 3:
    no storage _3    # of the end of a scope
    _0 = 1: Int
    return
block 4:
    no storage _3    # of the end of a scope
    go to block 5    # of a choice
block 5:
    _0 = 3: Int
    return
"#;
    assert_eq!(bodies_named(&["code"], source), expected.trim_start());
}

/// REQ-CG-0109
#[test]
fn an_element_that_is_a_subject_is_read_once() {
    let source = r#"
verb code(abs cells: Array[Int, 4], erg n: Int) -> Int {
    return case cells[n] { 1 => 2, 2 => 4, _ => 0, };
}
"#;
    let expected = r#"
body code
    _0: result, Int
    _1: parameter cells, abs Array[Int, 4]
    _2: parameter n, Int
    _3: temporary, Int
    _4: temporary, Int
    _5: temporary, Bool
block 0:
    storage _3
    storage _4
    _4 = _2
    _3 = _1[_4]
    storage _5
    _5 = _3 == 1: Int    # of a choice
    if _5 go to block 1, otherwise block 2    # of a choice
block 1:
    _0 = 2: Int
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    return
block 2:
    _5 = _3 == 2: Int    # of a choice
    if _5 go to block 3, otherwise block 4    # of a choice
block 3:
    _0 = 4: Int
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    return
block 4:
    _0 = 0: Int
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["code"], source), expected.trim_start());
}

/// REQ-CG-0109
#[test]
fn a_wildcard_matches_what_no_arm_before_it_asks_for() {
    let source = r#"
verb last(erg ready: Bool, erg n: Int) -> Int {
    return case ready { true if n > 2 => 1, false => 2, _ => 3, };
}
"#;
    let expected = r#"
body last
    _0: result, Int
    _1: parameter ready, Bool
    _2: parameter n, Int
    _3: temporary, Bool
block 0:
    if _1 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _3
    _3 = _2 > 2: Int
    if _3 go to block 3, otherwise block 4    # of a choice
block 2:
    _0 = 2: Int
    return
block 3:
    no storage _3    # of the end of a scope
    _0 = 1: Int
    return
block 4:
    no storage _3    # of the end of a scope
    go to block 5    # of a choice
block 5:
    _0 = 3: Int
    return
"#;
    assert_eq!(bodies_named(&["last"], source), expected.trim_start());
}

/// REQ-CG-0109
#[test]
fn a_bool_is_asked_behind_the_guard_of_a_wildcard() {
    let source = r#"
verb first(erg ready: Bool, erg n: Int) -> Int {
    return case ready { _ if n > 2 => 1, true => 2, false => 3, };
}
"#;
    let expected = r#"
body first
    _0: result, Int
    _1: parameter ready, Bool
    _2: parameter n, Int
    _3: temporary, Bool
block 0:
    go to block 1    # of a choice
block 1:
    storage _3
    _3 = _2 > 2: Int
    if _3 go to block 2, otherwise block 3    # of a choice
block 2:
    no storage _3    # of the end of a scope
    _0 = 1: Int
    return
block 3:
    no storage _3    # of the end of a scope
    if _1 go to block 4, otherwise block 5    # of a choice
block 4:
    _0 = 2: Int
    return
block 5:
    _0 = 3: Int
    return
"#;
    assert_eq!(bodies_named(&["first"], source), expected.trim_start());
}

/// REQ-CG-0109
#[test]
fn a_number_behind_which_only_a_wildcard_stands_is_not_compared_again() {
    let source = r#"
verb code(erg n: Int) -> Int { return case n { -0 => 0, _ if n > 2 => 1, _ => 3, }; }
"#;
    let expected = r#"
body code
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, Bool
    _3: temporary, Bool
block 0:
    storage _2
    _2 = _1 == 0: Int    # of a choice
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    _0 = 0: Int
    no storage _2    # of the end of a scope
    return
block 2:
    storage _3
    _3 = _1 > 2: Int
    if _3 go to block 3, otherwise block 4    # of a choice
block 3:
    no storage _3    # of the end of a scope
    _0 = 1: Int
    no storage _2    # of the end of a scope
    return
block 4:
    no storage _3    # of the end of a scope
    go to block 5    # of a choice
block 5:
    _0 = 3: Int
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["code"], source), expected.trim_start());
}
