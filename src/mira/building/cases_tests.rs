//! The bodies that a `case` over an enum means, by their text.

use super::tests::bodies_named;

/// REQ-CG-0109
#[test]
fn an_enum_is_asked_once_for_its_variant() {
    let source = r#"
struct Page { erg size: Int, }
enum Shape { Empty, Line(Int), Sheet(Page, Page), }
verb width(abs shape: Shape) -> Int {
    return case shape { Shape.Line(n) => n, Shape.Sheet(_, back) => back.size, Shape.Empty => 0, };
}
"#;
    let expected = r#"
body width
    _0: result, Int
    _1: parameter shape, abs <root>::Shape
    _2: binding n, Int
    _3: binding back, abs <root>::Page
block 0:
    case _1, variant 1 go to block 1, variant 2 go to block 2, variant 0 go to block 3    # of a choice
block 1:
    storage _2
    _2 = _1.(variant 1, slot 0)
    _0 = _2
    no storage _2    # of the end of a scope
    return
block 2:
    storage _3
    _3 = observe _1.(variant 2, slot 1)
    _0 = _3.size
    no storage _3    # of the end of a scope
    return
block 3:
    _0 = 0: Int
    return
"#;
    assert_eq!(bodies_named(&["width"], source), expected.trim_start());
}

/// REQ-CG-0109, REQ-CG-0052
#[test]
fn a_case_dat_hands_the_payload_over_to_the_arm() {
    let source = r#"
struct Page { erg size: Int, }
enum Shape { Empty, Line(Int), Sheet(Page, Page), }
verb front(dat shape: Shape) -> Page {
    erg page = case dat shape { Shape.Sheet(front, _) => front, _ => Page { size: 0, }, };
    return page;
}
"#;
    let expected = r#"
body front
    _0: result, erg <root>::Page
    _1: parameter shape, dat <root>::Shape
    _2: binding page, erg <root>::Page
    _3: binding front, dat <root>::Page
block 0:
    storage _2
    case _1, variant 2 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _3
    _3 = hand over _1.(variant 2, slot 0)
    _2 = hand over _3
    no storage _3    # of the end of a scope
    go to block 3    # of a choice
block 2:
    _2 = <root>::Page { size: 0: Int }
    go to block 3    # of a choice
block 3:
    _0 = hand over _2
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["front"], source), expected.trim_start());
}

/// REQ-CG-0109, REQ-OWN-0012
#[test]
fn a_guard_observes_the_payload_and_the_next_arm_that_matches_follows_it() {
    let source = r#"
struct Page { erg size: Int, }
enum Shape { Empty, Line(Int), Sheet(Page, Page), }
verb wide(abs page: Page) -> Bool { return page.size > 9; }
verb front(dat shape: Shape) -> Int {
    case dat shape {
        Shape.Sheet(front, _) if wide(page: abs front) => { return front.size; },
        Shape.Sheet(_, back) => { return back.size; },
        _ => { return 0; },
    };
}
"#;
    let expected = r#"
body front
    _0: result, Int
    _1: parameter shape, dat <root>::Shape
    _2: binding front, abs <root>::Page
    _3: temporary, Bool
    _4: binding front, dat <root>::Page
    _5: binding back, dat <root>::Page
block 0:
    case _1, variant 2 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _2
    _2 = observe _1.(variant 2, slot 0)
    storage _3
    _3 = call <root>::wide(abs observe _2), go to block 3
block 2:
    _0 = 0: Int
    return
block 3:
    if _3 go to block 4, otherwise block 5    # of a choice
block 4:
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    storage _4
    _4 = hand over _1.(variant 2, slot 0)
    _0 = _4.size
    no storage _4    # of the end of a scope
    return
block 5:
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    go to block 6    # of a choice
block 6:
    storage _5
    _5 = hand over _1.(variant 2, slot 1)
    _0 = _5.size
    no storage _5    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["front"], source), expected.trim_start());
}

/// REQ-CG-0109
#[test]
fn behind_the_guard_of_a_wildcard_the_subject_is_asked_again() {
    let source = r#"
enum Mode { Off, On, Idle, }
verb code(abs mode: Mode, erg n: Int) -> Int {
    return case mode { Mode.Off => 0, _ if n > 2 => 1, Mode.On => 2, Mode.Idle => 3, };
}
"#;
    let expected = r#"
body code
    _0: result, Int
    _1: parameter mode, abs <root>::Mode
    _2: parameter n, Int
    _3: temporary, Bool
block 0:
    case _1, variant 0 go to block 1, otherwise block 2    # of a choice
block 1:
    _0 = 0: Int
    return
block 2:
    storage _3
    _3 = _2 > 2: Int
    if _3 go to block 3, otherwise block 4    # of a choice
block 3:
    no storage _3    # of the end of a scope
    _0 = 1: Int
    return
block 4:
    no storage _3    # of the end of a scope
    case _1, variant 1 go to block 5, variant 2 go to block 6    # of a choice
block 5:
    _0 = 2: Int
    return
block 6:
    _0 = 3: Int
    return
"#;
    assert_eq!(bodies_named(&["code"], source), expected.trim_start());
}

/// REQ-CG-0109
#[test]
fn a_subject_that_no_pattern_asks_about_is_not_asked() {
    let source = r#"
struct Page { erg size: Int, }
enum Shape { Empty, Line(Int), Sheet(Page, Page), }
verb any(abs shape: Shape) -> Int { return case shape { _ => 2, }; }
verb guarded(abs shape: Shape, erg n: Int) -> Int {
    return case shape { _ if n > 2 => 1, Shape.Empty => 0, _ => 3, };
}
"#;
    let expected = r#"
body any
    _0: result, Int
    _1: parameter shape, abs <root>::Shape
    _2: temporary, abs <root>::Shape
block 0:
    storage _2
    _2 = observe _1
    go to block 1    # of a choice
block 1:
    _0 = 2: Int
    no storage _2    # of the end of a scope
    return
body guarded
    _0: result, Int
    _1: parameter shape, abs <root>::Shape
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
    case _1, variant 0 go to block 4, otherwise block 5    # of a choice
block 4:
    _0 = 0: Int
    return
block 5:
    _0 = 3: Int
    return
"#;
    assert_eq!(bodies_named(&["any", "guarded"], source), expected.trim_start());
}

/// REQ-CG-0105, REQ-CG-0109
#[test]
fn what_a_case_only_names_stays_with_its_owner() {
    let source = r#"
struct Page { erg size: Int, }
verb size(erg n: Int) -> Int {
    erg left = Page { size: n, };
    erg right = Page { size: 2, };
    case n { 1 => left, _ => right, };
    return left.size;
}
"#;
    let expected = r#"
body size
    _0: result, Int
    _1: parameter n, Int
    _2: binding left, erg <root>::Page
    _3: binding right, erg <root>::Page
    _4: temporary, Bool
    _5: temporary, abs <root>::Page
    _6: temporary, abs <root>::Page
block 0:
    storage _2
    _2 = <root>::Page { size: _1 }
    storage _3
    _3 = <root>::Page { size: 2: Int }
    storage _4
    _4 = _1 == 1: Int    # of a choice
    if _4 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _5
    _5 = observe _2
    no storage _5    # of the end of a scope
    go to block 3    # of a choice
block 2:
    storage _6
    _6 = observe _3
    no storage _6    # of the end of a scope
    go to block 3    # of a choice
block 3:
    no storage _4    # of the end of a scope
    _0 = _2.size
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["size"], source), expected.trim_start());
}

/// REQ-CG-0105, REQ-CG-0109
#[test]
fn an_observed_case_owns_the_payload_that_an_arm_takes() {
    let source = r#"
struct Page { erg size: Int, }
enum Shape { Empty, Line(Int), Sheet(Page, Page), }
verb seen(dat shape: Shape) -> Int {
    abs kept = ref case dat shape { Shape.Sheet(front, _) => front, _ => Page { size: 1, }, };
    return kept.size;
}
"#;
    let expected = r#"
body seen
    _0: result, Int
    _1: parameter shape, dat <root>::Shape
    _2: temporary, erg <root>::Page
    _3: binding front, dat <root>::Page
    _4: binding kept, abs <root>::Page
block 0:
    storage _2
    case _1, variant 2 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _3
    _3 = hand over _1.(variant 2, slot 0)
    _2 = hand over _3
    no storage _3    # of the end of a scope
    go to block 3    # of a choice
block 2:
    _2 = <root>::Page { size: 1: Int }
    go to block 3    # of a choice
block 3:
    storage _4
    _4 = observe _2
    _0 = _4.size
    no storage _4    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}

/// REQ-CG-0105, REQ-CG-0109
#[test]
fn an_observed_case_observes_the_payload_that_an_arm_only_names() {
    let source = r#"
struct Page { erg size: Int, }
enum Shape { Empty, Line(Int), Sheet(Page, Page), }
verb seen(abs shape: Shape, abs page: Page) -> Int {
    abs kept = ref case shape { Shape.Sheet(front, _) => front, _ => page, };
    return kept.size;
}
"#;
    let expected = r#"
body seen
    _0: result, Int
    _1: parameter shape, abs <root>::Shape
    _2: parameter page, abs <root>::Page
    _3: temporary, abs <root>::Page
    _4: binding front, abs <root>::Page
    _5: binding kept, abs <root>::Page
block 0:
    storage _3
    case _1, variant 2 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _4
    _4 = observe _1.(variant 2, slot 0)
    _3 = observe _4
    no storage _4    # of the end of a scope
    go to block 3    # of a choice
block 2:
    _3 = observe _2
    go to block 3    # of a choice
block 3:
    storage _5
    _5 = observe _3
    _0 = _5.size
    no storage _5    # of the end of a scope
    no storage _3    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}

/// REQ-CG-0105, REQ-CG-0109
#[test]
fn a_view_in_a_payload_stays_a_view_in_a_case_dat() {
    let source = r#"
struct Page { erg size: Int, }
verb seen(dat found: Option[abs Page], abs page: Page) -> Int {
    abs kept = ref case dat found { Option.Some(held) => held, Option.None => page, };
    return kept.size;
}
"#;
    let expected = r#"
body seen
    _0: result, Int
    _1: parameter found, dat Option[abs <root>::Page]
    _2: parameter page, abs <root>::Page
    _3: temporary, abs <root>::Page
    _4: binding held, abs <root>::Page
    _5: binding kept, abs <root>::Page
block 0:
    storage _3
    case _1, variant 0 go to block 1, variant 1 go to block 2    # of a choice
block 1:
    storage _4
    _4 = observe _1.(variant 0, slot 0)
    _3 = observe _4
    no storage _4    # of the end of a scope
    go to block 3    # of a choice
block 2:
    _3 = observe _2
    go to block 3    # of a choice
block 3:
    storage _5
    _5 = observe _3
    _0 = _5.size
    no storage _5    # of the end of a scope
    no storage _3    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}
