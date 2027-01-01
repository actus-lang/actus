//! Where the owners of a body end, by its text.

use super::tests::bodies_named;

/// REQ-CG-0112, REQ-CLEAN-0005
#[test]
fn the_owner_that_came_last_ends_first() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb held(dat page: Page, dat other: Page) {
    erg first = made(n: 1);
    erg second = made(n: 2);
}
"#;
    let expected = r#"
body held
    _0: parameter page, dat <root>::Page
    _1: parameter other, dat <root>::Page
    _2: binding first, erg <root>::Page
    _3: binding second, erg <root>::Page
block 0:
    storage _2
    _2 = call <root>::made(1: Int), go to block 1
block 1:
    storage _3
    _3 = call <root>::made(2: Int), go to block 2
block 2:
    end _3    # of the end of a scope
    no storage _3    # of the end of a scope
    end _2    # of the end of a scope
    no storage _2    # of the end of a scope
    end _1    # of the end of a scope
    end _0    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["held"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CLEAN-0013
#[test]
fn a_partly_moved_owner_ends_in_the_parts_that_are_left() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
struct Pair { erg left: Page, erg right: Page, }
verb pair(erg n: Int) -> Pair { return Pair { left: made(n: n), right: made(n: n + 1), }; }
struct Book { erg pair: Pair, erg last: Page, }
verb front(dat book: Book) -> Page { return book.pair.left; }
"#;
    let expected = r#"
body front
    _0: result, erg <root>::Page
    _1: parameter book, dat <root>::Book
block 0:
    _0 = hand over _1.pair.left
    end _1.last    # of the end of a scope
    end _1.pair.right    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["front"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CLEAN-0036
#[test]
fn a_place_ends_its_value_when_the_new_one_is_ready() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
struct Pair { erg left: Page, erg right: Page, }
verb pair(erg n: Int) -> Pair { return Pair { left: made(n: n), right: made(n: n + 1), }; }
verb turned(ins pair: Pair) { pair.left = made(n: pair.left.size + 1); }
"#;
    let expected = r#"
body turned
    _0: parameter pair, ins <root>::Pair
    _1: temporary, erg <root>::Page
    _2: temporary, Int
block 0:
    storage _1
    storage _2
    _2 = _0.left.size + 1: Int
    _1 = call <root>::made(_2), go to block 1
block 1:
    no storage _2    # of the end of a scope
    end _0.left
    _0.left = hand over _1
    no storage _1    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["turned"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CLEAN-0089
#[test]
fn an_element_ends_before_it_takes_a_new_value() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb put(ins pages: Array[Page, 2], dat page: Page, erg n: Int) { pages[n] = page; }
"#;
    let expected = r#"
body put
    _0: parameter pages, ins Array[<root>::Page, 2]
    _1: parameter page, dat <root>::Page
    _2: parameter n, Int
    _3: temporary, Int
    _4: temporary, erg <root>::Page
block 0:
    storage _3
    _3 = _2
    storage _4
    _4 = hand over _1
    end _0[_3]
    _0[_3] = hand over _4
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["put"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CLEAN-0103
#[test]
fn a_value_without_an_end_that_acts_has_none() {
    let source = r#"
struct Size { erg width: Int, }
struct Text { erg size: Size, erg bytes: Buffer, }
verb held(dat size: Size, dat text: Text, dat sizes: Array[Size, 2], dat texts: Array[Text, 2]) -> Int { return size.width; }
verb any[T](dat thing: T) -> Int { return 1; }
verb number[T: Numeric](erg thing: T) -> Int { return 1; }
"#;
    let expected = r#"
body held
    _0: result, Int
    _1: parameter size, dat <root>::Size
    _2: parameter text, dat <root>::Text
    _3: parameter sizes, dat Array[<root>::Size, 2]
    _4: parameter texts, dat Array[<root>::Text, 2]
block 0:
    _0 = _1.width
    end _4    # of the end of a scope
    end _2    # of the end of a scope
    return
body any
    _0: result, Int
    _1: parameter thing, dat T
block 0:
    _0 = 1: Int
    end _1    # of the end of a scope
    return
body number
    _0: result, Int
    _1: parameter thing, T
block 0:
    _0 = 1: Int
    return
"#;
    assert_eq!(bodies_named(&["held", "any", "number"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CLEAN-0024
#[test]
fn an_owner_that_one_path_hands_over_ends_on_the_other_one() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb eat(dat page: Page) { println(int: page.size); }
verb given(dat page: Page, erg n: Int) {
    if n > 1 { eat(page: dat page); }
}
"#;
    let expected = r#"
body given
    _0: parameter page, dat <root>::Page
    _1: parameter n, Int
    _2: temporary, Bool
block 0:
    storage _2
    _2 = _1 > 1: Int
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    call <root>::eat(dat hand over _0), go to block 3
block 2:
    end _0
    go to block 4    # of a choice
block 3:
    go to block 4    # of a choice
block 4:
    no storage _2    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["given"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CLEAN-0019, REQ-CLEAN-0024
#[test]
fn what_one_path_leaves_of_an_owner_ends_in_its_parts() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
struct Pair { erg left: Page, erg right: Page, }
verb pair(erg n: Int) -> Pair { return Pair { left: made(n: n), right: made(n: n + 1), }; }
verb eat(dat page: Page) { println(int: page.size); }
verb used(dat pair: Pair) { eat(page: dat pair.right); }
verb given(dat pair: Pair, erg n: Int) {
    if n > 1 { used(pair: dat pair); } else { eat(page: dat pair.left); }
}
"#;
    let expected = r#"
body given
    _0: parameter pair, dat <root>::Pair
    _1: parameter n, Int
    _2: temporary, Bool
block 0:
    storage _2
    _2 = _1 > 1: Int
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    call <root>::used(dat hand over _0), go to block 3
block 2:
    call <root>::eat(dat hand over _0.left), go to block 5
block 3:
    go to block 4    # of a choice
block 4:
    no storage _2    # of the end of a scope
    return    # of the end of a scope
block 5:
    end _0.right
    go to block 4    # of a choice
"#;
    assert_eq!(bodies_named(&["given"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CLEAN-0013
#[test]
fn a_known_variant_ends_only_what_it_holds() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
enum Shape { Empty, Line(Int), Sheet(Page, Page), }
verb code(dat shape: Shape) -> Int {
    case shape { Shape.Empty => { return 1; }, Shape.Line(_) => { return 2; }, Shape.Sheet(_, _) => { return 3; }, };
}
"#;
    let expected = r#"
body code
    _0: result, Int
    _1: parameter shape, dat <root>::Shape
block 0:
    case _1, variant 0 go to block 1, variant 1 go to block 2, variant 2 go to block 3    # of a choice
block 1:
    _0 = 1: Int
    return
block 2:
    _0 = 2: Int
    return
block 3:
    _0 = 3: Int
    end _1    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["code"], source), expected.trim_start());
}

/// REQ-CG-0112
#[test]
fn behind_a_case_the_variant_is_not_known_any_more() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
enum Shape { Empty, Line(Int), Sheet(Page, Page), }
verb code(dat shape: Shape) -> Int {
    case shape { Shape.Empty => { println(int: 1); }, _ => { println(int: 2); }, };
    return 0;
}
"#;
    let expected = r#"
body code
    _0: result, Int
    _1: parameter shape, dat <root>::Shape
block 0:
    case _1, variant 0 go to block 1, otherwise block 2    # of a choice
block 1:
    call println int(1: Int), go to block 3
block 2:
    call println int(2: Int), go to block 5
block 3:
    go to block 4    # of a choice
block 4:
    _0 = 0: Int
    end _1    # of the end of a scope
    return
block 5:
    go to block 4    # of a choice
"#;
    assert_eq!(bodies_named(&["code"], source), expected.trim_start());
}

/// REQ-CG-0112
#[test]
fn a_new_value_has_a_variant_that_is_not_known() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
enum Shape { Empty, Line(Int), Sheet(Page, Page), }
verb code(dat shape: Shape, erg n: Int) -> Int {
    case shape { Shape.Empty => { println(int: n); }, _ => { return 2; }, };
    shape = Shape.Sheet(made(n: 1), made(n: 2));
    return 1;
}
"#;
    let expected = r#"
body code
    _0: result, Int
    _1: parameter shape, dat <root>::Shape
    _2: parameter n, Int
    _3: temporary, erg <root>::Shape
    _4: temporary, erg <root>::Page
    _5: temporary, erg <root>::Page
block 0:
    case _1, variant 0 go to block 1, otherwise block 2    # of a choice
block 1:
    call println int(_2), go to block 3
block 2:
    _0 = 2: Int
    end _1    # of the end of a scope
    return
block 3:
    go to block 4    # of a choice
block 4:
    storage _3
    storage _4
    _4 = call <root>::made(1: Int), go to block 5
block 5:
    storage _5
    _5 = call <root>::made(2: Int), go to block 6
block 6:
    _3 = <root>::Shape variant 2(0: hand over _4, 1: hand over _5)
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    _1 = hand over _3
    no storage _3    # of the end of a scope
    _0 = 1: Int
    end _1    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["code"], source), expected.trim_start());
}
