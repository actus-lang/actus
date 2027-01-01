//! The bodies that the loops mean, by their text.

use super::tests::bodies_named;

/// REQ-CG-0103, REQ-CG-0110
#[test]
fn a_loop_goes_back_to_its_turn_and_a_break_goes_on_behind_it() {
    let source = r#"
verb count(erg n: Int) -> Int {
    loop {
        erg next = n + 3;
        if next > 20 { break; }
        if next == 9 { n = 10; continue; }
        n = next;
    }
    return n;
}
"#;
    let expected = r#"
body count
    _0: result, Int
    _1: parameter n, Int
    _2: binding next, Int
    _3: temporary, Bool
    _4: temporary, Bool
block 0:
    go to block 1    # of a loop
block 1:
    storage _2
    _2 = _1 + 3: Int
    storage _3
    _3 = _2 > 20: Int
    if _3 go to block 2, otherwise block 3    # of a choice
block 2:
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    go to block 4
block 3:
    no storage _3    # of the end of a scope
    storage _4
    _4 = _2 == 9: Int
    if _4 go to block 5, otherwise block 6    # of a choice
block 4:
    _0 = _1
    return
block 5:
    _1 = 10: Int
    no storage _4    # of the end of a scope
    no storage _2    # of the end of a scope
    go to block 1
block 6:
    no storage _4    # of the end of a scope
    _1 = _2
    no storage _2    # of the end of a scope
    go to block 1    # of a loop
"#;
    assert_eq!(bodies_named(&["count"], source), expected.trim_start());
}

/// REQ-CG-0100, REQ-CG-0110
#[test]
fn nothing_stands_behind_a_loop_without_a_break() {
    let source = r#"
verb until(erg n: Int) -> Int {
    loop { n += 1; if n > 9 { return n; } }
}
"#;
    let expected = r#"
body until
    _0: result, Int
    _1: parameter n, Int
    _2: temporary, Bool
block 0:
    go to block 1    # of a loop
block 1:
    _1 = _1 + 1: Int
    storage _2
    _2 = _1 > 9: Int
    if _2 go to block 2, otherwise block 3    # of a choice
block 2:
    _0 = _1
    no storage _2    # of the end of a scope
    return
block 3:
    no storage _2    # of the end of a scope
    go to block 1    # of a loop
"#;
    assert_eq!(bodies_named(&["until"], source), expected.trim_start());
}

/// REQ-CG-0110
#[test]
fn a_range_evaluates_its_bounds_once_and_counts_below_the_end() {
    let source = r#"
verb turns(abs cells: Array[Int, 4], erg n: Int) {
    for erg i in cells[0]..n {
        if i == 2 { continue; }
        n = 1;
    }
}
"#;
    let expected = r#"
body turns
    _0: parameter cells, abs Array[Int, 4]
    _1: parameter n, Int
    _2: binding i, Int
    _3: temporary, Bool
    _4: temporary, Int
    _5: temporary, Int
    _6: temporary, Bool
block 0:
    storage _2
    storage _3
    storage _4
    _4 = 0: Int
    _2 = _0[_4]
    storage _5
    _5 = _1
    go to block 1    # of a loop
block 1:
    _3 = _2 < _5    # of a loop
    if _3 go to block 2, otherwise block 3    # of a loop
block 2:
    storage _6
    _6 = _2 == 2: Int
    if _6 go to block 4, otherwise block 5    # of a choice
block 3:
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return    # of the end of a scope
block 4:
    no storage _6    # of the end of a scope
    go to block 6
block 5:
    no storage _6    # of the end of a scope
    _1 = 1: Int
    go to block 6    # of a loop
block 6:
    _2 = _2 + 1: Int    # of a loop
    go to block 1    # of a loop
"#;
    assert_eq!(bodies_named(&["turns"], source), expected.trim_start());
}

/// REQ-CG-0100, REQ-CG-0110
#[test]
fn a_break_out_of_a_range_goes_on_where_the_range_ends() {
    let source = r#"
verb first(erg n: Int) -> Int {
    for erg i in 0..9 { if i == n { break; } }
    return n;
}
"#;
    let expected = r#"
body first
    _0: result, Int
    _1: parameter n, Int
    _2: binding i, Int
    _3: temporary, Bool
    _4: temporary, Bool
block 0:
    storage _2
    storage _3
    _2 = 0: Int
    go to block 1    # of a loop
block 1:
    _3 = _2 < 9: Int    # of a loop
    if _3 go to block 2, otherwise block 3    # of a loop
block 2:
    storage _4
    _4 = _2 == _1
    if _4 go to block 4, otherwise block 5    # of a choice
block 3:
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    _0 = _1
    return
block 4:
    no storage _4    # of the end of a scope
    go to block 3
block 5:
    no storage _4    # of the end of a scope
    go to block 6    # of a loop
block 6:
    _2 = _2 + 1: Int    # of a loop
    go to block 1    # of a loop
"#;
    assert_eq!(bodies_named(&["first"], source), expected.trim_start());
}

/// REQ-CG-0110
#[test]
fn a_body_that_changes_the_number_never_passes_the_largest_one() {
    let source = r#"
verb jumps() -> Int {
    erg turns = 0;
    for erg i: u8 in 0..255 { i = 255; turns += 1; }
    return turns;
}
"#;
    let expected = r#"
body jumps
    _0: result, Int
    _1: binding turns, Int
    _2: binding i, u8
    _3: temporary, Bool
block 0:
    storage _1
    _1 = 0: Int
    storage _2
    storage _3
    _2 = 0: u8
    go to block 1    # of a loop
block 1:
    _3 = _2 < 255: u8    # of a loop
    if _3 go to block 2, otherwise block 3    # of a loop
block 2:
    _2 = 255: u8
    _1 = _1 + 1: Int
    go to block 4    # of a loop
block 3:
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    _0 = _1
    no storage _1    # of the end of a scope
    return
block 4:
    _3 = _2 < 255: u8    # of a loop
    if _3 go to block 5, otherwise block 3    # of a loop
block 5:
    _2 = _2 + 1: u8    # of a loop
    go to block 1    # of a loop
"#;
    assert_eq!(bodies_named(&["jumps"], source), expected.trim_start());
}

/// REQ-CG-0110, REQ-TYPE-0074
#[test]
fn a_loop_over_an_array_stops_at_the_last_element() {
    let source = r#"
verb total(abs cells: Array[u8, 256]) -> u8 {
    erg sum = 0u8;
    for erg i: u8 in cells { sum = sum ^ cells[i]; }
    return sum;
}
"#;
    let expected = r#"
body total
    _0: result, u8
    _1: parameter cells, abs Array[u8, 256]
    _2: binding sum, u8
    _3: binding i, u8
    _4: temporary, Bool
    _5: temporary, u8
block 0:
    storage _2
    _2 = 0: u8
    storage _3
    storage _4
    _3 = 0: u8    # of a loop
    go to block 1    # of a loop
block 1:
    storage _5
    _5 = _3
    _2 = _2 ^ _1[_5]
    no storage _5    # of the end of a scope
    go to block 2    # of a loop
block 2:
    _4 = _3 < 255: u8    # of a loop
    if _4 go to block 3, otherwise block 4    # of a loop
block 3:
    _3 = _3 + 1: u8    # of a loop
    go to block 1    # of a loop
block 4:
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    _0 = _2
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["total"], source), expected.trim_start());
}

/// REQ-CG-0110
#[test]
fn the_last_element_of_an_array_of_any_size_is_made_from_its_parameter() {
    let source = r#"
verb total[N: Usize](abs cells: Array[Int, N]) -> Int {
    erg sum = 0;
    for erg i in cells { sum += cells[i]; }
    return sum;
}
"#;
    let expected = r#"
body total
    _0: result, Int
    _1: parameter cells, abs Array[Int, N]
    _2: binding sum, Int
    _3: binding i, Int
    _4: temporary, Bool
    _5: temporary, Usize
    _6: temporary, Int
    _7: temporary, Int
block 0:
    storage _2
    _2 = 0: Int
    storage _3
    storage _4
    _3 = 0: Int    # of a loop
    storage _5
    storage _6
    _5 = N: Usize - 1: Usize    # of a loop
    _6 = _5 as Int    # of a loop
    go to block 1    # of a loop
block 1:
    storage _7
    _7 = _3
    _2 = _2 + _1[_7]
    no storage _7    # of the end of a scope
    go to block 2    # of a loop
block 2:
    _4 = _3 < _6    # of a loop
    if _4 go to block 3, otherwise block 4    # of a loop
block 3:
    _3 = _3 + 1: Int    # of a loop
    go to block 1    # of a loop
block 4:
    no storage _6    # of the end of a scope
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    _0 = _2
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["total"], source), expected.trim_start());
}

/// REQ-CG-0100, REQ-CG-0110
#[test]
fn a_change_and_a_break_end_a_range_at_one_block() {
    let source = r#"
verb first(erg n: Int) -> Int {
    for erg i in 0..n { if i == 2 { break; } i += 1; }
    return n;
}
"#;
    let expected = r#"
body first
    _0: result, Int
    _1: parameter n, Int
    _2: binding i, Int
    _3: temporary, Bool
    _4: temporary, Int
    _5: temporary, Bool
block 0:
    storage _2
    storage _3
    _2 = 0: Int
    storage _4
    _4 = _1
    go to block 1    # of a loop
block 1:
    _3 = _2 < _4    # of a loop
    if _3 go to block 2, otherwise block 3    # of a loop
block 2:
    storage _5
    _5 = _2 == 2: Int
    if _5 go to block 4, otherwise block 5    # of a choice
block 3:
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    _0 = _1
    return
block 4:
    no storage _5    # of the end of a scope
    go to block 3
block 5:
    no storage _5    # of the end of a scope
    _2 = _2 + 1: Int
    go to block 6    # of a loop
block 6:
    _3 = _2 < _4    # of a loop
    if _3 go to block 7, otherwise block 3    # of a loop
block 7:
    _2 = _2 + 1: Int    # of a loop
    go to block 1    # of a loop
"#;
    assert_eq!(bodies_named(&["first"], source), expected.trim_start());
}

/// REQ-CG-0110, REQ-CLEAN-0101
#[test]
fn the_array_of_a_loop_is_evaluated_once() {
    let source = r#"
verb made() -> Array[Int, 3] { return Array[Int, 3](); }
verb turns() -> Int {
    erg sum = 0;
    for erg i in made() { sum += i; break; }
    return sum;
}
"#;
    let expected = r#"
body turns
    _0: result, Int
    _1: binding sum, Int
    _2: temporary, erg Array[Int, 3]
    _3: binding i, Int
    _4: temporary, Bool
block 0:
    storage _1
    _1 = 0: Int
    storage _2
    _2 = call <root>::made(), go to block 1
block 1:
    no storage _2    # of the end of a scope
    storage _3
    storage _4
    _3 = 0: Int    # of a loop
    go to block 2    # of a loop
block 2:
    _1 = _1 + _3
    go to block 3
block 3:
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    _0 = _1
    no storage _1    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["turns"], source), expected.trim_start());
}

/// REQ-CG-0110, REQ-CG-0082
#[test]
fn a_loop_over_a_box_counts_what_the_box_holds() {
    let source = r#"
verb turns(abs cells: Boxed[Array[Int, 4]]) { for erg i in cells { println(int: i); } }
"#;
    let expected = r#"
body turns
    _0: parameter cells, abs Boxed[Array[Int, 4]]
    _1: binding i, Int
    _2: temporary, Bool
block 0:
    storage _1
    storage _2
    _1 = 0: Int    # of a loop
    go to block 1    # of a loop
block 1:
    call println int(_1), go to block 2
block 2:
    go to block 3    # of a loop
block 3:
    _2 = _1 < 3: Int    # of a loop
    if _2 go to block 4, otherwise block 5    # of a loop
block 4:
    _1 = _1 + 1: Int    # of a loop
    go to block 1    # of a loop
block 5:
    no storage _2    # of the end of a scope
    no storage _1    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["turns"], source), expected.trim_start());
}
