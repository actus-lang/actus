//! The bodies of choices whose value is only observed, by their text.

use super::tests::bodies_named;

/// REQ-CG-0105, REQ-CG-0108, REQ-CLEAN-0082
#[test]
fn what_every_arm_makes_has_one_owner_behind_the_choice() {
    let source = r#"
struct Page { erg size: Int, }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb seen(erg n: Int) -> Int {
    abs page = ref if n == 0 { erg first = made(n: 6); first.size = 7; first } else { made(n: 8) };
    return page.size;
}
"#;
    let expected = r#"
body seen
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, erg <root>::Page
    _3: temporary, Bool
    _4: binding first, erg <root>::Page
    _5: binding page, abs <root>::Page
block 0:
    storage _2
    storage _3
    _3 = _1 == 0: Int
    if _3 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _4
    _4 = call <root>::made(6: Int), go to block 3
block 2:
    _2 = call <root>::made(8: Int), go to block 5
block 3:
    _4.size = 7: Int
    _2 = hand over _4
    no storage _4    # of the end of a scope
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
    go to block 4    # of a choice
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}

/// REQ-CG-0105, REQ-CG-0108
#[test]
fn what_the_arms_name_keeps_its_owner_and_is_observed() {
    let source = r#"
struct Page { erg size: Int, }
verb seen(abs left: Page, erg n: Int) -> Int {
    erg right = Page { size: n, };
    abs page = ref if n == 0 { left } else { abs other = ref right; other };
    return page.size;
}
"#;
    let expected = r#"
body seen
    _0: result, Int
    _1: parameter left, abs <root>::Page
    _2: parameter n, Int
    _3: binding right, erg <root>::Page
    _4: temporary, abs <root>::Page
    _5: temporary, Bool
    _6: binding other, abs <root>::Page
    _7: binding page, abs <root>::Page
block 0:
    storage _3
    _3 = <root>::Page { size: _2 }
    storage _4
    storage _5
    _5 = _2 == 0: Int
    if _5 go to block 1, otherwise block 2    # of a choice
block 1:
    _4 = observe _1
    go to block 3    # of a choice
block 2:
    storage _6
    _6 = observe _3
    _4 = observe _6
    no storage _6    # of the end of a scope
    go to block 3    # of a choice
block 3:
    no storage _5    # of the end of a scope
    storage _7
    _7 = observe _4
    _0 = _7.size
    no storage _7    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}

/// REQ-CG-0105, REQ-CG-0108
#[test]
fn what_every_arm_calls_for_has_one_owner() {
    let source = r#"
struct Page { erg size: Int, }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb seen(erg n: Int) -> Int {
    abs kept = ref if n == 0 { made(n: 6) } else { made(n: 8) };
    return kept.size;
}
"#;
    let expected = r#"
body seen
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, erg <root>::Page
    _3: temporary, Bool
    _4: binding kept, abs <root>::Page
block 0:
    storage _2
    storage _3
    _3 = _1 == 0: Int
    if _3 go to block 1, otherwise block 2    # of a choice
block 1:
    _2 = call <root>::made(6: Int), go to block 3
block 2:
    _2 = call <root>::made(8: Int), go to block 5
block 3:
    go to block 4    # of a choice
block 4:
    no storage _3    # of the end of a scope
    storage _4
    _4 = observe _2
    _0 = _4.size
    no storage _4    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 5:
    go to block 4    # of a choice
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}

/// REQ-CG-0105, REQ-CG-0108
#[test]
fn what_an_arm_gives_to_observe_has_no_new_owner() {
    let source = r#"
struct Page { erg size: Int, }
verb find(abs page: Page) -> abs Page { return page; }
verb seen(abs left: Page, abs right: Page, erg n: Int) -> Int {
    abs found = ref if n == 1 { find(page: abs left) } else { find(page: abs right) };
    return found.size;
}
"#;
    let expected = r#"
body seen
    _0: result, Int
    _1: parameter left, abs <root>::Page
    _2: parameter right, abs <root>::Page
    _3: parameter n, Int
    _4: temporary, abs <root>::Page
    _5: temporary, Bool
    _6: binding found, abs <root>::Page
block 0:
    storage _4
    storage _5
    _5 = _3 == 1: Int
    if _5 go to block 1, otherwise block 2    # of a choice
block 1:
    _4 = call <root>::find(abs observe _1), go to block 3
block 2:
    _4 = call <root>::find(abs observe _2), go to block 5
block 3:
    go to block 4    # of a choice
block 4:
    no storage _5    # of the end of a scope
    storage _6
    _6 = observe _4
    _0 = _6.size
    no storage _6    # of the end of a scope
    no storage _4    # of the end of a scope
    return
block 5:
    go to block 4    # of a choice
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}

/// REQ-CG-0106, REQ-CG-0108
#[test]
fn a_choice_before_a_part_that_changes_it_is_settled_as_observed() {
    let source = r#"
struct Page { erg size: Int, }
struct Pair { abs page: Page, mark: Int, }
verb pair(abs left: Page, abs right: Page, erg n: Int) -> Int {
    erg pair = Pair { page: if n == 0 { left } else { right }, mark: if n > 2 { n = 1; n } else { 4 }, };
    return pair.page.size + pair.mark;
}
"#;
    let expected = r#"
body pair
    _0: result, Int
    _1: parameter left, abs <root>::Page
    _2: parameter right, abs <root>::Page
    _3: parameter n, Int
    _4: temporary, abs <root>::Page
    _5: temporary, Bool
    _6: temporary, Int
    _7: temporary, Bool
    _8: binding pair, erg <root>::Pair
block 0:
    storage _4
    storage _5
    _5 = _3 == 0: Int
    if _5 go to block 1, otherwise block 2    # of a choice
block 1:
    _4 = observe _1
    go to block 3    # of a choice
block 2:
    _4 = observe _2
    go to block 3    # of a choice
block 3:
    no storage _5    # of the end of a scope
    storage _6
    storage _7
    _7 = _3 > 2: Int
    if _7 go to block 4, otherwise block 5    # of a choice
block 4:
    _3 = 1: Int
    _6 = _3
    go to block 6    # of a choice
block 5:
    _6 = 4: Int
    go to block 6    # of a choice
block 6:
    no storage _7    # of the end of a scope
    storage _8
    _8 = <root>::Pair { page: observe _4, mark: _6 }
    _0 = _8.page.size + _8.mark
    no storage _8    # of the end of a scope
    no storage _6    # of the end of a scope
    no storage _4    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["pair"], source), expected.trim_start());
}

/// REQ-CG-0105, REQ-CG-0108
#[test]
fn what_one_arm_makes_has_an_owner_beside_the_choice() {
    let source = r#"
struct Page { erg size: Int, }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb seen(abs page: Page, erg n: Int) -> Int {
    abs kept = ref if n == 0 { page } else { made(n: 8) };
    return kept.size;
}
"#;
    let expected = r#"
body seen
    _0: result, Int
    _1: parameter page, abs <root>::Page
    _2: parameter n, Int
    _3: temporary, erg <root>::Page
    _4: temporary, abs <root>::Page
    _5: temporary, Bool
    _6: binding kept, abs <root>::Page
block 0:
    storage _3
    storage _4
    storage _5
    _5 = _2 == 0: Int
    if _5 go to block 1, otherwise block 2    # of a choice
block 1:
    _4 = observe _1
    go to block 3    # of a choice
block 2:
    _3 = call <root>::made(8: Int), go to block 4
block 3:
    no storage _5    # of the end of a scope
    storage _6
    _6 = observe _4
    _0 = _6.size
    no storage _6    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    return
block 4:
    _4 = observe _3    # of a choice
    go to block 3    # of a choice
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}
