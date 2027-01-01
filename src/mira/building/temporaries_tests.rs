//! How long the values stay that an action makes on its way, by the text of the bodies.

use super::tests::bodies_named;

/// REQ-CG-0113, REQ-CLEAN-0040
#[test]
fn what_an_action_observes_ends_right_behind_it() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb seen(abs page: Page) -> Int { return page.size; }
verb both(abs left: Page, abs right: Page) -> Int { return left.size + right.size; }
verb asked() -> Int {
    erg sum = both(left: abs made(n: 1), right: abs made(n: 2));
    return seen(page: abs made(n: sum));
}
"#;
    let expected = r#"
body asked
    _0: result, Int
    _1: binding sum, Int
    _2: temporary, erg <root>::Page
    _3: temporary, erg <root>::Page
    _4: temporary, erg <root>::Page
block 0:
    storage _1
    storage _2
    _2 = call <root>::made(1: Int), go to block 1
block 1:
    storage _3
    _3 = call <root>::made(2: Int), go to block 2
block 2:
    _1 = call <root>::both(abs observe _2, abs observe _3), go to block 3
block 3:
    end _3    # of the end of a scope
    no storage _3    # of the end of a scope
    end _2    # of the end of a scope
    no storage _2    # of the end of a scope
    storage _4
    _4 = call <root>::made(_1), go to block 4
block 4:
    _0 = call <root>::seen(abs observe _4), go to block 5
block 5:
    end _4    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _1    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["asked"], source), expected.trim_start());
}

/// REQ-CG-0113, REQ-CLEAN-0101
#[test]
fn what_a_number_is_read_from_ends_before_the_next_part() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
struct Pair { erg left: Page, erg right: Page, }
verb pair(erg n: Int) -> Pair { return Pair { left: made(n: n), right: made(n: n + 1), }; }
verb seen(abs page: Page) -> Int { return page.size; }
verb sum() -> Int { return pair(n: 1).right.size + seen(page: abs made(n: 5)); }
"#;
    let expected = r#"
body sum
    _0: result, Int
    _1: temporary, Int
    _2: temporary, erg <root>::Pair
    _3: temporary, Int
    _4: temporary, erg <root>::Page
block 0:
    storage _1
    storage _2
    _2 = call <root>::pair(1: Int), go to block 1
block 1:
    _1 = _2.right.size
    end _2    # of the end of a scope
    no storage _2    # of the end of a scope
    storage _3
    storage _4
    _4 = call <root>::made(5: Int), go to block 2
block 2:
    _3 = call <root>::seen(abs observe _4), go to block 3
block 3:
    end _4    # of the end of a scope
    no storage _4    # of the end of a scope
    _0 = _1 + _3
    no storage _3    # of the end of a scope
    no storage _1    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["sum"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CG-0113
#[test]
fn a_part_that_is_taken_out_leaves_the_others_to_end() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
struct Pair { erg left: Page, erg right: Page, }
verb pair(erg n: Int) -> Pair { return Pair { left: made(n: n), right: made(n: n + 1), }; }
verb taken() -> Page { return pair(n: 1).left; }
"#;
    let expected = r#"
body taken
    _0: result, erg <root>::Page
    _1: temporary, erg <root>::Pair
block 0:
    storage _1
    _1 = call <root>::pair(1: Int), go to block 1
block 1:
    _0 = hand over _1.left
    end _1.right    # of the end of a scope
    no storage _1    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["taken"], source), expected.trim_start());
}

/// REQ-CG-0113, REQ-CLEAN-0090
#[test]
fn the_rest_of_a_value_ends_before_the_next_argument_is_made() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
struct Pair { erg left: Page, erg right: Page, }
verb pair(erg n: Int) -> Pair { return Pair { left: made(n: n), right: made(n: n + 1), }; }
verb both(dat left: Page, dat right: Page) { println(int: left.size + right.size); }
verb given() { both(left: dat pair(n: 1).left, right: dat made(n: 5)); }
"#;
    let expected = r#"
body given
    _0: temporary, erg <root>::Page
    _1: temporary, erg <root>::Pair
    _2: temporary, erg <root>::Page
block 0:
    storage _0
    storage _1
    _1 = call <root>::pair(1: Int), go to block 1
block 1:
    _0 = hand over _1.left
    end _1.right    # of the end of a scope
    no storage _1    # of the end of a scope
    storage _2
    _2 = call <root>::made(5: Int), go to block 2
block 2:
    call <root>::both(dat hand over _0, dat hand over _2), go to block 3
block 3:
    no storage _2    # of the end of a scope
    no storage _0    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["given"], source), expected.trim_start());
}

/// REQ-CG-0112, REQ-CLEAN-0036
#[test]
fn a_new_value_waits_until_the_old_one_has_ended() {
    let source = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
struct Pair { erg left: Page, erg right: Page, }
verb pair(erg n: Int) -> Pair { return Pair { left: made(n: n), right: made(n: n + 1), }; }
struct Size { erg width: Int, }
verb fresh(ins kept: Pair, ins size: Size) {
    kept = Pair { left: made(n: 1), right: made(n: 2), };
    size = Size { width: 3, };
}
"#;
    let expected = r#"
body fresh
    _0: parameter kept, ins <root>::Pair
    _1: parameter size, ins <root>::Size
    _2: temporary, erg <root>::Pair
    _3: temporary, erg <root>::Page
    _4: temporary, erg <root>::Page
block 0:
    storage _2
    storage _3
    _3 = call <root>::made(1: Int), go to block 1
block 1:
    storage _4
    _4 = call <root>::made(2: Int), go to block 2
block 2:
    _2 = <root>::Pair { left: hand over _3, right: hand over _4 }
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    end _0
    _0 = hand over _2
    no storage _2    # of the end of a scope
    _1 = <root>::Size { width: 3: Int }
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["fresh"], source), expected.trim_start());
}

/// REQ-CG-0108, REQ-CLEAN-0098
#[test]
fn what_an_arm_of_a_case_names_stays_inside_an_arm_that_hands_over() {
    let source = r#"
verb left(dat text: Buffer, erg n: Int, erg asked: Bool) -> Buffer {
    case n { 1 => if asked { case n { _ => text, }; } else { Buffer[3] }, _ => text, };
    return text; }
"#;
    let expected = r#"
body left
    _0: result, erg Buffer
    _1: parameter text, dat Buffer
    _2: parameter n, Int
    _3: parameter asked, Bool
    _4: temporary, Bool
    _5: temporary, Int
    _6: temporary, abs Buffer
    _7: temporary, erg Buffer
    _8: temporary, abs Buffer
block 0:
    storage _4
    _4 = _2 == 1: Int    # of a choice
    if _4 go to block 1, otherwise block 2    # of a choice
block 1:
    if _3 go to block 3, otherwise block 4    # of a choice
block 2:
    storage _8
    _8 = observe _1
    no storage _8    # of the end of a scope
    go to block 8    # of a choice
block 3:
    storage _5
    _5 = _2
    go to block 5    # of a choice
block 4:
    storage _7
    _7 = Buffer[3: Int]
    end _7    # of the end of a scope
    no storage _7    # of the end of a scope
    go to block 7    # of a choice
block 5:
    storage _6
    _6 = observe _1
    no storage _6    # of the end of a scope
    go to block 6    # of a choice
block 6:
    no storage _5    # of the end of a scope
    go to block 7    # of a choice
block 7:
    go to block 8    # of a choice
block 8:
    no storage _4    # of the end of a scope
    _0 = hand over _1
    return
"#;
    assert_eq!(bodies_named(&["left"], source), expected.trim_start());
}

/// REQ-CG-0113, REQ-CLEAN-0093
#[test]
fn what_a_view_in_an_arm_observes_lasts_for_the_turn() {
    let source = r#"
struct Note { n: Int, } struct Row { abs note: Note, }
verb rows(erg n: Int) -> Int {
    loop {
        if n > 9 { return n; }
        erg row = if n > 5 { Row { note: ref Note { n: 1, }, } } else { Row { note: ref Note { n: 2, }, } };
        n += row.note.n;
} }
"#;
    let expected = r#"
body rows
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, Bool
    _3: binding row, erg <root>::Row
    _4: temporary, Bool
    _5: temporary, erg <root>::Note
    _6: temporary, erg <root>::Note
block 0:
    go to block 1    # of a loop
block 1:
    storage _5
    storage _6
    storage _2
    _2 = _1 > 9: Int
    if _2 go to block 2, otherwise block 3    # of a choice
block 2:
    _0 = _1
    no storage _2    # of the end of a scope
    no storage _6    # of the end of a scope
    no storage _5    # of the end of a scope
    return
block 3:
    no storage _2    # of the end of a scope
    storage _3
    storage _4
    _4 = _1 > 5: Int
    if _4 go to block 4, otherwise block 5    # of a choice
block 4:
    _5 = <root>::Note { n: 1: Int }
    _3 = <root>::Row { note: observe _5 }
    go to block 6    # of a choice
block 5:
    _6 = <root>::Note { n: 2: Int }
    _3 = <root>::Row { note: observe _6 }
    go to block 6    # of a choice
block 6:
    no storage _4    # of the end of a scope
    _1 = _1 + _3.note.n
    no storage _3    # of the end of a scope
    no storage _6    # of the end of a scope
    no storage _5    # of the end of a scope
    go to block 1    # of a loop
"#;
    assert_eq!(bodies_named(&["rows"], source), expected.trim_start());
}

/// REQ-CG-0103, REQ-CG-0113
#[test]
fn a_break_ends_what_lasts_for_the_turn() {
    let source = r#"
struct Note { n: Int, } struct Row { abs note: Note, }
verb rows(erg n: Int) -> Int {
    loop {
        if n > 7 { break; }
        erg row = Row { note: ref Note { n: 1, }, };
        n += row.note.n;
    }
    return n;
}
"#;
    let expected = r#"
body rows
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, Bool
    _3: binding row, erg <root>::Row
    _4: temporary, erg <root>::Note
block 0:
    go to block 1    # of a loop
block 1:
    storage _4
    storage _2
    _2 = _1 > 7: Int
    if _2 go to block 2, otherwise block 3    # of a choice
block 2:
    no storage _2    # of the end of a scope
    no storage _4    # of the end of a scope
    go to block 4
block 3:
    no storage _2    # of the end of a scope
    storage _3
    _4 = <root>::Note { n: 1: Int }
    _3 = <root>::Row { note: observe _4 }
    _1 = _1 + _3.note.n
    no storage _3    # of the end of a scope
    no storage _4    # of the end of a scope
    go to block 1    # of a loop
block 4:
    _0 = _1
    return
"#;
    assert_eq!(bodies_named(&["rows"], source), expected.trim_start());
}

/// REQ-CG-0108, REQ-CLEAN-0098
#[test]
fn what_an_arm_of_an_if_hands_to_nobody_ends_there() {
    let source = r#"
verb left(dat text: Buffer, erg n: Int) {
    case n { 1 => if n > 0 { text } else { Buffer[3] }, _ => Buffer[4], };
}
"#;
    let expected = r#"
body left
    _0: parameter text, dat Buffer
    _1: parameter n, Int
    _2: temporary, Bool
    _3: temporary, Bool
    _4: temporary, erg Buffer
    _5: temporary, erg Buffer
    _6: temporary, erg Buffer
block 0:
    storage _2
    _2 = _1 == 1: Int    # of a choice
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _3
    _3 = _1 > 0: Int
    if _3 go to block 3, otherwise block 4    # of a choice
block 2:
    storage _6
    _6 = Buffer[4: Int]
    end _6    # of the end of a scope
    no storage _6    # of the end of a scope
    end _0
    go to block 6    # of a choice
block 3:
    storage _4
    _4 = hand over _0
    end _4    # of the end of a scope
    no storage _4    # of the end of a scope
    go to block 5    # of a choice
block 4:
    end _0
    storage _5
    _5 = Buffer[3: Int]
    end _5    # of the end of a scope
    no storage _5    # of the end of a scope
    go to block 5    # of a choice
block 5:
    no storage _3    # of the end of a scope
    go to block 6    # of a choice
block 6:
    no storage _2    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["left"], source), expected.trim_start());
}

/// REQ-CG-0113
#[test]
fn a_part_that_nobody_takes_is_not_taken_out() {
    let source = r#"
struct Pair { erg left: Buffer, erg right: Buffer, }
verb pair(erg n: Int) -> Pair { return Pair { left: Buffer[n], right: Buffer[n], }; }
verb left(erg n: Int) {
    case n { 1 => if n > 0 { pair(n: 3).left } else { Buffer[4] }, _ => Buffer[5], };
}
"#;
    let expected = r#"
body left
    _0: parameter n, Int
    _1: temporary, Bool
    _2: temporary, Bool
    _3: temporary, abs Buffer
    _4: temporary, erg <root>::Pair
    _5: temporary, erg Buffer
    _6: temporary, erg Buffer
block 0:
    storage _1
    _1 = _0 == 1: Int    # of a choice
    if _1 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _2
    _2 = _0 > 0: Int
    if _2 go to block 3, otherwise block 4    # of a choice
block 2:
    storage _6
    _6 = Buffer[5: Int]
    end _6    # of the end of a scope
    no storage _6    # of the end of a scope
    go to block 7    # of a choice
block 3:
    storage _3
    storage _4
    _4 = call <root>::pair(3: Int), go to block 5
block 4:
    storage _5
    _5 = Buffer[4: Int]
    end _5    # of the end of a scope
    no storage _5    # of the end of a scope
    go to block 6    # of a choice
block 5:
    _3 = observe _4.left
    end _4    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    go to block 6    # of a choice
block 6:
    no storage _2    # of the end of a scope
    go to block 7    # of a choice
block 7:
    no storage _1    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["left"], source), expected.trim_start());
}
