//! How a part of the contents of a box leaves it, and what ends then.

use super::tests::bodies_named;

const BOXES: &str = r#"
struct Page { erg title: Buffer, erg body: Buffer, number: Int }
verb made() -> Buffer { return Buffer[1]; }
verb passed(dat page: Boxed[Page]) -> Boxed[Page] { return page; }
"#;

fn assert_body(name: &str, source: &str, expected: &str) {
    let source = format!("{BOXES}{source}");
    assert_eq!(bodies_named(&[name], &source), expected.trim_start());
}

/// REQ-CG-0115, REQ-STD-0023
#[test]
fn a_box_that_lost_a_field_ends_what_is_left_and_frees_its_block() {
    let source = "verb taken(dat page: Boxed[Page]) -> Buffer { return page.title; }";
    assert_body(
        "taken",
        source,
        r#"
body taken
    _0: result, erg Buffer
    _1: parameter page, dat Boxed[<root>::Page]
block 0:
    _0 = hand over _1.contents.title
    end _1.contents.body    # of the end of a scope
    free _1    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0115, REQ-STD-0023
#[test]
fn a_box_that_got_its_field_back_ends_whole() {
    let source = "verb renewed(dat given: Boxed[Page]) -> Int { erg page = given; \
erg title = page.title; page.title = made(); return page.number; }";
    assert_body(
        "renewed",
        source,
        r#"
body renewed
    _0: result, Int
    _1: parameter given, dat Boxed[<root>::Page]
    _2: binding page, erg Boxed[<root>::Page]
    _3: binding title, erg Buffer
    _4: temporary, erg Buffer
block 0:
    storage _2
    _2 = hand over _1
    storage _3
    _3 = hand over _2.contents.title
    storage _4
    _4 = call <root>::made(), go to block 1
block 1:
    _2.contents.title = hand over _4
    no storage _4    # of the end of a scope
    _0 = _2.contents.number
    end _3    # of the end of a scope
    no storage _3    # of the end of a scope
    end _2    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0115, REQ-STD-0023
#[test]
fn a_box_that_nothing_names_frees_its_block_when_a_field_is_taken() {
    let source =
        "verb first(dat page: Boxed[Page]) -> Buffer { return passed(page: dat page).title; }";
    assert_body(
        "first",
        source,
        r#"
body first
    _0: result, erg Buffer
    _1: parameter page, dat Boxed[<root>::Page]
    _2: temporary, erg Boxed[<root>::Page]
block 0:
    storage _2
    _2 = call <root>::passed(dat hand over _1), go to block 1
block 1:
    _0 = hand over _2.contents.title
    end _2.contents.body    # of the end of a scope
    free _2    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0115, REQ-STD-0023
#[test]
fn a_box_in_a_box_loses_its_field_alone() {
    let source = "struct Shelf { erg page: Boxed[Page], erg spare: Buffer }
verb inner(dat shelf: Boxed[Shelf]) -> Buffer { return shelf.page.title; }";
    assert_body(
        "inner",
        source,
        r#"
body inner
    _0: result, erg Buffer
    _1: parameter shelf, dat Boxed[<root>::Shelf]
block 0:
    _0 = hand over _1.contents.page.contents.title
    end _1.contents.spare    # of the end of a scope
    end _1.contents.page.contents.body    # of the end of a scope
    free _1.contents.page    # of the end of a scope
    free _1    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0115, REQ-CLEAN-0036
#[test]
fn a_new_box_follows_the_rest_of_the_one_before() {
    let source = "verb exchanged(dat page: Boxed[Page], dat next: Boxed[Page]) -> Buffer { \
erg title = page.title; page = next; return title; }";
    assert_body(
        "exchanged",
        source,
        r#"
body exchanged
    _0: result, erg Buffer
    _1: parameter page, dat Boxed[<root>::Page]
    _2: parameter next, dat Boxed[<root>::Page]
    _3: binding title, erg Buffer
    _4: temporary, erg Boxed[<root>::Page]
block 0:
    storage _3
    _3 = hand over _1.contents.title
    storage _4
    _4 = hand over _2
    end _1.contents.body
    free _1
    _1 = hand over _4
    no storage _4    # of the end of a scope
    _0 = hand over _3
    no storage _3    # of the end of a scope
    end _1    # of the end of a scope
    return
"#,
    );
}
