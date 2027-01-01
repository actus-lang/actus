//! The bodies that a `?` means, by their text.

use super::tests::bodies_named;

/// REQ-CG-0103, REQ-CG-0111
#[test]
fn a_try_takes_the_ok_out_and_leaves_with_the_err() {
    let source = r#"
struct Page { erg size: Int, }
verb load(erg n: Int) -> Result[Page, Int] { if n > 3 { return Err(n); } return Ok(Page { size: n, }); }
verb size(erg n: Int) -> Result[Int, Int] {
    erg page = load(n: n)?;
    return Ok(page.size);
}
"#;
    let expected = r#"
body size
    _0: result, erg Result[Int, Int]
    _1: parameter n, Int
    _2: binding page, erg <root>::Page
    _3: temporary, erg Result[<root>::Page, Int]
block 0:
    storage _2
    storage _3
    _3 = call <root>::load(_1), go to block 1
block 1:
    case _3, variant 0 go to block 2, variant 1 go to block 3    # of `?`
block 2:
    _2 = hand over _3.(variant 0, slot 0)
    _0 = Result[Int, Int] variant 0(0: _2.size)
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 3:
    _0 = Result[Int, Int] variant 1(0: _3.(variant 1, slot 0))    # of `?`
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return    # of `?`
"#;
    assert_eq!(bodies_named(&["size"], source), expected.trim_start());
}

/// REQ-CG-0111, REQ-OWN-0121
#[test]
fn a_returned_try_hands_the_ok_on() {
    let source = r#"
struct Page { erg size: Int, }
verb load(erg n: Int) -> Result[Page, Int] { if n > 3 { return Err(n); } return Ok(Page { size: n, }); }
verb again(erg n: Int) -> Result[Page, Int] { return load(n: n + 1)?; }
"#;
    let expected = r#"
body again
    _0: result, erg Result[<root>::Page, Int]
    _1: parameter n, Int
    _2: temporary, erg Result[<root>::Page, Int]
    _3: temporary, Int
block 0:
    storage _2
    storage _3
    _3 = _1 + 1: Int
    _2 = call <root>::load(_3), go to block 1
block 1:
    case _2, variant 0 go to block 2, variant 1 go to block 3    # of `?`
block 2:
    _0 = Result[<root>::Page, Int] variant 0(0: hand over _2.(variant 0, slot 0))    # of `?`
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 3:
    _0 = Result[<root>::Page, Int] variant 1(0: _2.(variant 1, slot 0))    # of `?`
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return    # of `?`
"#;
    assert_eq!(bodies_named(&["again"], source), expected.trim_start());
}

/// REQ-CG-0111, REQ-CG-0057
#[test]
fn a_try_of_an_ok_that_holds_nothing_only_leaves_or_goes_on() {
    let source = r#"
verb ready(erg n: Int) -> Result[Void, Int] { if n > 3 { return Err(n); } return Ok(); }
verb twice(erg n: Int) -> Result[Void, Int] {
    ready(n: n)?;
    return Ok();
}
"#;
    let expected = r#"
body twice
    _0: result, erg Result[Void, Int]
    _1: parameter n, Int
    _2: temporary, erg Result[Void, Int]
block 0:
    storage _2
    _2 = call <root>::ready(_1), go to block 1
block 1:
    case _2, variant 0 go to block 2, variant 1 go to block 3    # of `?`
block 2:
    no storage _2    # of the end of a scope
    _0 = Result[Void, Int] variant 0()
    return
block 3:
    _0 = Result[Void, Int] variant 1(0: _2.(variant 1, slot 0))    # of `?`
    no storage _2    # of the end of a scope
    return    # of `?`
"#;
    assert_eq!(bodies_named(&["twice"], source), expected.trim_start());
}

/// REQ-CG-0108, REQ-CG-0111, REQ-VIEW-0109
#[test]
fn a_choice_before_a_try_is_observed_by_a_step() {
    let source = r#"
struct Note { abs page: Buffer, mark: Int, }
verb tried(erg n: Int) -> Result[Int, Int] { if n > 3 { return Err(9); } return Ok(n); }
verb noted(abs page: Buffer, erg first: Bool, erg n: Int) -> Result[Note, Int] {
    return Ok(Note { page: if first { page } else { page }, mark: tried(n: n)?, });
}
"#;
    let expected = r#"
body noted
    _0: result, erg Result[<root>::Note, Int]
    _1: parameter page, abs Buffer
    _2: parameter first, Bool
    _3: parameter n, Int
    _4: temporary, abs Buffer
    _5: temporary, abs Buffer
    _6: temporary, Int
    _7: temporary, erg Result[Int, Int]
    _8: temporary, erg <root>::Note
block 0:
    storage _4
    if _2 go to block 1, otherwise block 2    # of a choice
block 1:
    _4 = observe _1
    go to block 3    # of a choice
block 2:
    _4 = observe _1
    go to block 3    # of a choice
block 3:
    storage _5
    _5 = observe _4
    storage _6
    storage _7
    _7 = call <root>::tried(_3), go to block 4
block 4:
    case _7, variant 0 go to block 5, variant 1 go to block 6    # of `?`
block 5:
    _6 = _7.(variant 0, slot 0)
    storage _8
    _8 = <root>::Note { page: observe _5, mark: _6 }
    _0 = Result[<root>::Note, Int] variant 0(0: hand over _8)
    no storage _8    # of the end of a scope
    no storage _7    # of the end of a scope
    no storage _6    # of the end of a scope
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    return
block 6:
    _0 = Result[<root>::Note, Int] variant 1(0: _7.(variant 1, slot 0))    # of `?`
    no storage _7    # of the end of a scope
    no storage _6    # of the end of a scope
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    return    # of `?`
"#;
    assert_eq!(bodies_named(&["noted"], source), expected.trim_start());
}

/// REQ-CG-0111, REQ-CG-0057
#[test]
fn an_err_that_holds_nothing_is_handed_on_empty() {
    let source = r#"
verb load(erg n: Int) -> Result[Int, Void] { if n > 3 { return Err(); } return Ok(n); }
verb next(erg n: Int) -> Result[Int, Void] {
    erg kept = load(n: n)?;
    return Ok(kept);
}
"#;
    let expected = r#"
body next
    _0: result, erg Result[Int, Void]
    _1: parameter n, Int
    _2: binding kept, Int
    _3: temporary, erg Result[Int, Void]
block 0:
    storage _2
    storage _3
    _3 = call <root>::load(_1), go to block 1
block 1:
    case _3, variant 0 go to block 2, variant 1 go to block 3    # of `?`
block 2:
    _2 = _3.(variant 0, slot 0)
    _0 = Result[Int, Void] variant 0(0: _2)
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 3:
    _0 = Result[Int, Void] variant 1()    # of `?`
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return    # of `?`
"#;
    assert_eq!(bodies_named(&["next"], source), expected.trim_start());
}

/// REQ-CG-0111, REQ-CG-0052
#[test]
fn what_a_try_gives_to_observe_is_only_observed() {
    let source = r#"
struct Page { erg size: Int, }
verb find(abs page: Page) -> Result[abs Page, Int] { if page.size > 3 { return Err(1); } return Ok(page); }
verb seen(abs page: Page) -> Result[Int, Int] {
    abs found = ref find(page: abs page)?;
    return Ok(found.size);
}
"#;
    let expected = r#"
body seen
    _0: result, erg Result[Int, Int]
    _1: parameter page, abs <root>::Page
    _2: temporary, abs <root>::Page
    _3: temporary, erg Result[abs <root>::Page, Int]
    _4: binding found, abs <root>::Page
block 0:
    storage _2
    storage _3
    _3 = call <root>::find(abs observe _1), go to block 1
block 1:
    case _3, variant 0 go to block 2, variant 1 go to block 3    # of `?`
block 2:
    _2 = observe _3.(variant 0, slot 0)
    storage _4
    _4 = observe _2
    _0 = Result[Int, Int] variant 0(0: _4.size)
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 3:
    _0 = Result[Int, Int] variant 1(0: _3.(variant 1, slot 0))    # of `?`
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return    # of `?`
"#;
    assert_eq!(bodies_named(&["seen"], source), expected.trim_start());
}
