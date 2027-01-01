//! The bodies that an `if`, an `&&` and an `||` mean, by their text.

use super::tests::bodies_named;

/// REQ-CG-0108
#[test]
fn an_if_without_an_else_goes_on_behind_itself() {
    let source = r#"
verb top(erg n: Int) -> Int {
    if n > 9 { n = 9; }
    return n;
}
"#;
    let expected = r#"
body top
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, Bool
block 0:
    storage _2
    _2 = _1 > 9: Int
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    _1 = 9: Int
    go to block 2    # of a choice
block 2:
    no storage _2    # of the end of a scope
    _0 = _1
    return
"#;
    assert_eq!(bodies_named(&["top"], source), expected.trim_start());
}

/// REQ-CG-0108
#[test]
fn each_arm_puts_its_value_where_the_choice_is_taken() {
    let source = r#"
verb pick(erg n: Int) -> Int {
    erg kept = if n > 9 { n - 9 } else if n < 0 { erg less = -n; less } else { n };
    return kept + 1;
}
"#;
    let expected = r#"
body pick
    _0: result, Int
    _1: parameter n, Int
    _2: binding kept, Int
    _3: temporary, Bool
    _4: temporary, Bool
    _5: binding less, Int
block 0:
    storage _2
    storage _3
    _3 = _1 > 9: Int
    if _3 go to block 1, otherwise block 2    # of a choice
block 1:
    _2 = _1 - 9: Int
    go to block 3    # of a choice
block 2:
    storage _4
    _4 = _1 < 0: Int
    if _4 go to block 4, otherwise block 5    # of a choice
block 3:
    no storage _3    # of the end of a scope
    _0 = _2 + 1: Int
    no storage _2    # of the end of a scope
    return
block 4:
    storage _5
    _5 = - _1
    _2 = _5
    no storage _5    # of the end of a scope
    go to block 6    # of a choice
block 5:
    _2 = _1
    go to block 6    # of a choice
block 6:
    no storage _4    # of the end of a scope
    go to block 3    # of a choice
"#;
    assert_eq!(bodies_named(&["pick"], source), expected.trim_start());
}

/// REQ-CG-0108, REQ-CG-0103
#[test]
fn an_arm_that_leaves_hands_over_nothing() {
    let source = r#"
verb pick(erg n: Int) -> Int {
    erg kept = if n > 9 { return 0; } else { n * 2 };
    return kept;
}
"#;
    let expected = r#"
body pick
    _0: result, Int
    _1: parameter n, Int
    _2: binding kept, Int
    _3: temporary, Bool
block 0:
    storage _2
    storage _3
    _3 = _1 > 9: Int
    if _3 go to block 1, otherwise block 2    # of a choice
block 1:
    _0 = 0: Int
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 2:
    _2 = _1 * 2: Int
    go to block 3    # of a choice
block 3:
    no storage _3    # of the end of a scope
    _0 = _2
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["pick"], source), expected.trim_start());
}

/// REQ-CG-0108, REQ-CG-0009
#[test]
fn the_second_side_of_a_condition_is_evaluated_only_where_the_first_does_not_decide() {
    let source = r#"
verb inside(erg n: Int, abs cells: Array[Int, 4]) -> Int {
    if n >= 0 && n < 4 && !(cells[n] == 0 || n == 2) { return cells[n]; }
    return 0;
}
"#;
    let expected = r#"
body inside
    _0: result, Int
    _1: parameter n, Int
    _2: parameter cells, abs Array[Int, 4]
    _3: temporary, Bool
    _4: temporary, Int
    _5: temporary, Int
block 0:
    storage _3
    _3 = _1 >= 0: Int
    if _3 go to block 1, otherwise block 2    # of a choice
block 1:
    _3 = _1 < 4: Int
    if _3 go to block 3, otherwise block 2    # of a choice
block 2:
    no storage _3    # of the end of a scope
    _0 = 0: Int
    return
block 3:
    storage _4
    _4 = _1
    _3 = _2[_4] == 0: Int
    no storage _4    # of the end of a scope
    if _3 go to block 2, otherwise block 4    # of a choice
block 4:
    _3 = _1 == 2: Int
    if _3 go to block 2, otherwise block 5    # of a choice
block 5:
    storage _5
    _5 = _1
    _0 = _2[_5]
    no storage _5    # of the end of a scope
    no storage _3    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["inside"], source), expected.trim_start());
}

/// REQ-CG-0108
#[test]
fn a_name_or_a_constant_is_asked_where_it_lies() {
    let source = r#"
verb both(erg left: Bool, erg right: Bool) -> Int {
    if left && !right { return 1; } else { return 2; }
}
"#;
    let expected = r#"
body both
    _0: result, Int
    _1: parameter left, Bool
    _2: parameter right, Bool
block 0:
    if _1 go to block 1, otherwise block 2    # of a choice
block 1:
    if _2 go to block 2, otherwise block 3    # of a choice
block 2:
    _0 = 2: Int
    return
block 3:
    _0 = 1: Int
    return
"#;
    assert_eq!(bodies_named(&["both"], source), expected.trim_start());
}

/// REQ-CG-0108, REQ-CG-0009
#[test]
fn a_logical_value_is_decided_or_is_its_second_side() {
    let source = r#"
verb even(erg n: Int) -> Bool { return n % 2 == 0; }
verb fits(erg n: Int) -> Bool {
    erg small = n == 0 || even(n: n);
    return small && n < 9;
}
"#;
    let expected = r#"
body fits
    _0: result, Bool
    _1: parameter n, Int
    _2: binding small, Bool
    _3: temporary, Bool
block 0:
    storage _2
    storage _3
    _3 = _1 == 0: Int
    if _3 go to block 1, otherwise block 2    # of a choice
block 1:
    _2 = true: Bool    # of a choice
    go to block 4    # of a choice
block 2:
    _2 = call <root>::even(_1), go to block 3
block 3:
    go to block 4    # of a choice
block 4:
    no storage _3    # of the end of a scope
    if _2 go to block 5, otherwise block 6    # of a choice
block 5:
    _0 = _1 < 9: Int
    go to block 7    # of a choice
block 6:
    _0 = false: Bool    # of a choice
    go to block 7    # of a choice
block 7:
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["fits"], source), expected.trim_start());
}

/// REQ-CG-0103, REQ-CG-0108
#[test]
fn each_arm_of_a_returned_choice_leaves_by_itself() {
    let source = r#"
struct Page { erg size: Int, }
verb kept(dat left: Page, dat right: Page, erg n: Int) -> Page { return if n == 0 { left } else { right }; }
"#;
    let expected = r#"
body kept
    _0: result, erg <root>::Page
    _1: parameter left, dat <root>::Page
    _2: parameter right, dat <root>::Page
    _3: parameter n, Int
    _4: temporary, Bool
block 0:
    storage _4
    _4 = _3 == 0: Int
    if _4 go to block 1, otherwise block 2    # of a choice
block 1:
    _0 = hand over _1
    no storage _4    # of the end of a scope
    return
block 2:
    _0 = hand over _2
    no storage _4    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["kept"], source), expected.trim_start());
}

/// REQ-CG-0106, REQ-CG-0108
#[test]
fn a_part_before_a_choice_that_changes_it_is_settled() {
    let source = r#"
verb sum(erg n: Int) -> Int { return n + if n > 2 { n = 1; n } else { 4 }; }
"#;
    let expected = r#"
body sum
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, Int
    _3: temporary, Int
    _4: temporary, Bool
block 0:
    storage _2
    _2 = _1
    storage _3
    storage _4
    _4 = _1 > 2: Int
    if _4 go to block 1, otherwise block 2    # of a choice
block 1:
    _1 = 1: Int
    _3 = _1
    go to block 3    # of a choice
block 2:
    _3 = 4: Int
    go to block 3    # of a choice
block 3:
    no storage _4    # of the end of a scope
    _0 = _2 + _3
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["sum"], source), expected.trim_start());
}

/// REQ-CG-0051, REQ-CG-0108
#[test]
fn where_every_path_of_a_part_leaves_the_action_never_happens() {
    let source = r#"
struct Page { erg size: Int, }
verb two(erg left: Int, erg right: Int) -> Int { return left + right; }
verb left(abs cells: Array[Int, 4], erg n: Int) -> Int {
    return two(left: cells[n], right: if n > 1 { return 3; } else { return 4; });
}
"#;
    let expected = r#"
body left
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
    _5 = _2 > 1: Int
    if _5 go to block 1, otherwise block 2    # of a choice
block 1:
    _0 = 3: Int
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    return
block 2:
    _0 = 4: Int
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["left"], source), expected.trim_start());
}
