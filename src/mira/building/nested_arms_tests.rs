//! The bodies of observed choices whose arms choose or leave themselves, by their text.

use super::tests::bodies_named;

/// REQ-CG-0105, REQ-CG-0108
#[test]
fn what_an_if_in_an_arm_makes_has_the_owner_of_the_choice() {
    let source = r#"
struct Page { erg size: Int, }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb seen(erg n: Int) {
    abs kept = ref case n { 0 => { if n > 1 { erg first = made(n: 1); first; } else { made(n: 2); } }, _ => made(n: 3), };
    println(int: kept.size);
}
"#;
    let expected = r#"
body seen
    _0: parameter n, Int
    _1: temporary, erg <root>::Page
    _2: temporary, Bool
    _3: temporary, Bool
    _4: binding first, erg <root>::Page
    _5: binding kept, abs <root>::Page
block 0:
    storage _1
    storage _2
    _2 = _0 == 0: Int    # of a choice
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _3
    _3 = _0 > 1: Int
    if _3 go to block 3, otherwise block 4    # of a choice
block 2:
    _1 = call <root>::made(3: Int), go to block 9
block 3:
    storage _4
    _4 = call <root>::made(1: Int), go to block 5
block 4:
    _1 = call <root>::made(2: Int), go to block 7
block 5:
    _1 = hand over _4
    no storage _4    # of the end of a scope
    go to block 6    # of a choice
block 6:
    no storage _3    # of the end of a scope
    go to block 8    # of a choice
block 7:
    go to block 6    # of a choice
block 8:
    no storage _2    # of the end of a scope
    storage _5
    _5 = observe _1
    call println int(_5.size), go to block 10
block 9:
    go to block 8    # of a choice
block 10:
    no storage _5    # of the end of a scope
    no storage _1    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}

/// REQ-CG-0105, REQ-CG-0108
#[test]
fn what_an_else_if_makes_has_the_owner_of_the_choice() {
    let source = r#"
struct Page { erg size: Int, }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb seen(erg n: Int) {
    abs kept = ref if n < 2 { made(n: 1) } else if n < 4 { erg second = made(n: 2); second } else { made(n: 3) };
    println(int: kept.size);
}
"#;
    let expected = r#"
body seen
    _0: parameter n, Int
    _1: temporary, erg <root>::Page
    _2: temporary, Bool
    _3: temporary, Bool
    _4: binding second, erg <root>::Page
    _5: binding kept, abs <root>::Page
block 0:
    storage _1
    storage _2
    _2 = _0 < 2: Int
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    _1 = call <root>::made(1: Int), go to block 3
block 2:
    storage _3
    _3 = _0 < 4: Int
    if _3 go to block 5, otherwise block 6    # of a choice
block 3:
    go to block 4    # of a choice
block 4:
    no storage _2    # of the end of a scope
    storage _5
    _5 = observe _1
    call println int(_5.size), go to block 10
block 5:
    storage _4
    _4 = call <root>::made(2: Int), go to block 7
block 6:
    _1 = call <root>::made(3: Int), go to block 9
block 7:
    _1 = hand over _4
    no storage _4    # of the end of a scope
    go to block 8    # of a choice
block 8:
    no storage _3    # of the end of a scope
    go to block 4    # of a choice
block 9:
    go to block 8    # of a choice
block 10:
    no storage _5    # of the end of a scope
    no storage _1    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}

/// REQ-CG-0105, REQ-CG-0108
#[test]
fn what_a_case_in_an_arm_makes_has_the_owner_of_the_choice() {
    let source = r#"
struct Page { erg size: Int, }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb seen(erg n: Int) {
    abs kept = ref if n < 2 { made(n: 1) } else { case n { 2 => { erg two = made(n: 2); two; }, _ => made(n: 3), }; };
    println(int: kept.size);
}
"#;
    let expected = r#"
body seen
    _0: parameter n, Int
    _1: temporary, erg <root>::Page
    _2: temporary, Bool
    _3: temporary, Bool
    _4: binding two, erg <root>::Page
    _5: binding kept, abs <root>::Page
block 0:
    storage _1
    storage _2
    _2 = _0 < 2: Int
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    _1 = call <root>::made(1: Int), go to block 3
block 2:
    storage _3
    _3 = _0 == 2: Int    # of a choice
    if _3 go to block 5, otherwise block 6    # of a choice
block 3:
    go to block 4    # of a choice
block 4:
    no storage _2    # of the end of a scope
    storage _5
    _5 = observe _1
    call println int(_5.size), go to block 10
block 5:
    storage _4
    _4 = call <root>::made(2: Int), go to block 7
block 6:
    _1 = call <root>::made(3: Int), go to block 9
block 7:
    _1 = hand over _4
    no storage _4    # of the end of a scope
    go to block 8    # of a choice
block 8:
    no storage _3    # of the end of a scope
    go to block 4    # of a choice
block 9:
    go to block 8    # of a choice
block 10:
    no storage _5    # of the end of a scope
    no storage _1    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}

/// REQ-CG-0051, REQ-CG-0108
#[test]
fn an_arm_that_leaves_inside_its_value_names_nothing() {
    let source = r#"
struct Page { erg size: Int, }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb seen(erg n: Int) -> Int {
    abs kept = ref case n { 0 => made(n: 1), _ => made(n: if n > 5 { return 3; } else { return 4; }), };
    return kept.size;
}
"#;
    let expected = r#"
body seen
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, erg <root>::Page
    _3: temporary, Bool
    _4: temporary, Bool
    _5: binding kept, abs <root>::Page
block 0:
    storage _2
    storage _3
    _3 = _1 == 0: Int    # of a choice
    if _3 go to block 1, otherwise block 2    # of a choice
block 1:
    _2 = call <root>::made(1: Int), go to block 3
block 2:
    storage _4
    _4 = _1 > 5: Int
    if _4 go to block 5, otherwise block 6    # of a choice
block 3:
    go to block 4    # of a choice
block 4:
    no storage _3    # of the end of a scope
    storage _5
    _5 = observe _2
    _0 = _5.size
    no storage _5    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 5:
    _0 = 3: Int
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 6:
    _0 = 4: Int
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}
