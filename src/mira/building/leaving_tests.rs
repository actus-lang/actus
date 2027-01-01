//! The bodies in which control leaves inside a part of an action, by their text.

use super::tests::bodies_named;

/// REQ-CG-0051, REQ-CG-0108
#[test]
fn an_else_that_leaves_on_every_path_does_not_end_the_body() {
    let source = r#"
verb pick(erg n: Int) -> Int {
    if n > 9 { n = 1; } else if n > 5 { return 2; } else { return 3; }
    return n;
}
"#;
    let expected = r#"
body pick
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, Bool
    _3: temporary, Bool
block 0:
    storage _2
    _2 = _1 > 9: Int
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    _1 = 1: Int
    go to block 3    # of a choice
block 2:
    storage _3
    _3 = _1 > 5: Int
    if _3 go to block 4, otherwise block 5    # of a choice
block 3:
    no storage _2    # of the end of a scope
    _0 = _1
    return
block 4:
    _0 = 2: Int
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 5:
    _0 = 3: Int
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["pick"], source), expected.trim_start());
}

/// REQ-CG-0051, REQ-CG-0100
#[test]
fn what_stands_behind_a_return_is_not_there() {
    let source = r#"
verb pick(erg n: Int) -> Int {
    erg kept = if n > 9 { return 0; erg never = 5; if n > never { 2 } else { 3 } } else { n };
    return kept;
    erg late = 3;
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
    _2 = _1
    go to block 3    # of a choice
block 3:
    no storage _3    # of the end of a scope
    _0 = _2
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["pick"], source), expected.trim_start());
}

/// REQ-CG-0051, REQ-CG-0108
#[test]
fn a_second_side_that_leaves_ends_only_its_own_path() {
    let source = r#"
verb asked(erg n: Int) -> Int {
    if n > 2 && (if n > 5 { return 1; } else { return 2; }) { n = 4; }
    return n;
}
"#;
    let expected = r#"
body asked
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, Bool
    _3: temporary, Bool
block 0:
    storage _2
    _2 = _1 > 2: Int
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _3
    _3 = _1 > 5: Int
    if _3 go to block 3, otherwise block 4    # of a choice
block 2:
    no storage _2    # of the end of a scope
    _0 = _1
    return
block 3:
    _0 = 1: Int
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 4:
    _0 = 2: Int
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["asked"], source), expected.trim_start());
}

/// REQ-CG-0051, REQ-CG-0108
#[test]
fn a_logical_value_is_there_only_where_its_second_side_stays() {
    let source = r#"
verb kept(erg n: Int) -> Bool {
    erg small = n < 2 || (if n > 5 { return true; } else { return false; });
    return small;
}
"#;
    let expected = r#"
body kept
    _0: result, Bool
    _1: parameter n, Int
    _2: binding small, Bool
    _3: temporary, Bool
    _4: temporary, Bool
block 0:
    storage _2
    storage _3
    _3 = _1 < 2: Int
    if _3 go to block 1, otherwise block 2    # of a choice
block 1:
    _2 = true: Bool    # of a choice
    go to block 5    # of a choice
block 2:
    storage _4
    _4 = _1 > 5: Int
    if _4 go to block 3, otherwise block 4    # of a choice
block 3:
    _0 = true: Bool
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 4:
    _0 = false: Bool
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 5:
    no storage _3    # of the end of a scope
    _0 = _2
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["kept"], source), expected.trim_start());
}

/// REQ-CG-0051, REQ-CG-0109
#[test]
fn a_subject_that_leaves_is_evaluated_until_there() {
    let source = r#"
verb same(erg n: Int) -> Int { return n; }
verb pick(abs cells: Array[Int, 4], erg n: Int) -> Int {
    return case same(n: cells[n]) + (if n > 5 { return 1; } else { return 2; }) { 1 => 2, _ => 3, };
}
"#;
    let expected = r#"
body pick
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
    _3 = call <root>::same(_1[_4]), go to block 1
block 1:
    storage _5
    _5 = _2 > 5: Int
    if _5 go to block 2, otherwise block 3    # of a choice
block 2:
    _0 = 1: Int
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    return
block 3:
    _0 = 2: Int
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["pick"], source), expected.trim_start());
}

/// REQ-CG-0051, REQ-CG-0108
#[test]
fn an_action_that_never_happens_ends_only_its_arm() {
    let source = r#"
verb two(erg left: Int, erg right: Int) -> Int { return left + right; }
verb pick(erg n: Int) -> Int {
    if n > 4 {
        erg sum = two(left: 1, right: if n > 5 { return 3; } else { return 4; });
        n = sum;
    }
    return n;
}
"#;
    let expected = r#"
body pick
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, Bool
    _3: temporary, Bool
block 0:
    storage _2
    _2 = _1 > 4: Int
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _3
    _3 = _1 > 5: Int
    if _3 go to block 3, otherwise block 4    # of a choice
block 2:
    no storage _2    # of the end of a scope
    _0 = _1
    return
block 3:
    _0 = 3: Int
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 4:
    _0 = 4: Int
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["pick"], source), expected.trim_start());
}
