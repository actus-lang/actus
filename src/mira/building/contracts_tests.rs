//! What an arm of a `case dat` takes over and what a drop contract ends, by the text of the
//! bodies.

use super::tests::bodies_named;

/// REQ-CG-0112, REQ-CLEAN-0001
#[test]
fn what_an_arm_does_not_name_ends_before_what_it_declares() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
enum Shape { Empty, Sheet(Page, Page), }
verb front(dat shape: Shape) -> Int {
    case dat shape {
        Shape.Sheet(front, _) => { erg other = made(n: 3); return front.size; },
        _ => { return 0; },
    };
}
"#;
    let expected = r#"
body front
    _0: result, Int
    _1: parameter shape, dat <root>::Shape
    _2: binding front, dat <root>::Page
    _3: temporary, dat <root>::Page
    _4: binding other, erg <root>::Page
    _5: temporary, dat <root>::Shape
block 0:
    case _1, variant 1 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _2
    _2 = hand over _1.(variant 1, slot 0)
    storage _3
    _3 = hand over _1.(variant 1, slot 1)
    storage _4
    _4 = call <root>::made(3: Int), go to block 3
block 2:
    storage _5
    _5 = hand over _1
    _0 = 0: Int
    end _5    # of the end of a scope
    no storage _5    # of the end of a scope
    return
block 3:
    _0 = _2.size
    end _3    # of the end of a scope
    no storage _3    # of the end of a scope
    end _4    # of the end of a scope
    no storage _4    # of the end of a scope
    end _2    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["front"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CLEAN-0107
#[test]
fn an_enum_with_a_drop_contract_ends_whole() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
enum Shape { Empty, Sheet(Page, Page), }
perform Drop for Shape { verb drop(ins self: Shape) { println(int: 9); } }
verb ended(dat shape: Shape) -> Int {
    return case dat shape { Shape.Sheet(_, _) => 2, Shape.Empty => 0, };
}
"#;
    let expected = r#"
body ended
    _0: result, Int
    _1: parameter shape, dat <root>::Shape
    _2: temporary, dat <root>::Shape
    _3: temporary, dat <root>::Shape
block 0:
    case _1, variant 1 go to block 1, variant 0 go to block 2    # of a choice
block 1:
    storage _2
    _2 = hand over _1
    _0 = 2: Int
    end _2    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 2:
    storage _3
    _3 = hand over _1
    _0 = 0: Int
    end _3    # of the end of a scope
    no storage _3    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["ended"], source), expected.trim_start());
}

/// REQ-CG-0109, REQ-CG-0112
#[test]
fn what_has_no_end_that_acts_is_not_taken_over() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
struct Size { erg width: Int, }
enum Shape { Empty, Named(Size, Page), }
enum Plain { Empty, Wide(Size), }
verb code(dat shape: Shape, dat plain: Plain) -> Int {
    case dat plain { Plain.Wide(_) => { println(int: 1); }, _ => { println(int: 2); }, };
    return case dat shape { Shape.Named(_, _) => 1, Shape.Empty => 2, };
}
"#;
    let expected = r#"
body code
    _0: result, Int
    _1: parameter shape, dat <root>::Shape
    _2: parameter plain, dat <root>::Plain
    _3: temporary, dat <root>::Page
block 0:
    case _2, variant 1 go to block 1, otherwise block 2    # of a choice
block 1:
    call println int(1: Int), go to block 3
block 2:
    call println int(2: Int), go to block 5
block 3:
    go to block 4    # of a choice
block 4:
    case _1, variant 1 go to block 6, variant 0 go to block 7    # of a choice
block 5:
    go to block 4    # of a choice
block 6:
    storage _3
    _3 = hand over _1.(variant 1, slot 1)
    _0 = 1: Int
    end _3    # of the end of a scope
    no storage _3    # of the end of a scope
    return
block 7:
    _0 = 2: Int
    return
"#;
    assert_eq!(bodies_named(&["code"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CLEAN-0107
#[test]
fn a_known_variant_of_an_enum_with_a_drop_contract_ends_whole() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
enum Shape { Empty, Sheet(Page, Page), }
perform Drop for Shape { verb drop(ins self: Shape) { println(int: 9); } }
verb code(dat shape: Shape) -> Int {
    case shape { Shape.Empty => { return 1; }, _ => { return 2; }, };
}
"#;
    let expected = r#"
body code
    _0: result, Int
    _1: parameter shape, dat <root>::Shape
block 0:
    case _1, variant 0 go to block 1, otherwise block 2    # of a choice
block 1:
    _0 = 1: Int
    end _1    # of the end of a scope
    return
block 2:
    _0 = 2: Int
    end _1    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["code"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CLEAN-0102, REQ-CLEAN-0104
#[test]
fn a_contract_for_one_type_may_end_what_a_type_parameter_stands_for() {
    let source = r#"
struct Row[T] { erg n: Int, }
perform Drop for Row[Int] { verb drop(ins self: Row[Int]) { println(int: self.n); } }
verb known(dat ended: Row[Int], dat silent: Row[Bool]) -> Int { return 1; }
verb any[T](dat row: Row[T]) -> Int { return 1; }
"#;
    let expected = r#"
body known
    _0: result, Int
    _1: parameter ended, dat <root>::Row[Int]
    _2: parameter silent, dat <root>::Row[Bool]
block 0:
    _0 = 1: Int
    end _1    # of the end of a scope
    return
body any
    _0: result, Int
    _1: parameter row, dat <root>::Row[T]
block 0:
    _0 = 1: Int
    end _1    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["known", "any"], source), expected.trim_start());
}
