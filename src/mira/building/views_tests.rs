//! What a view reaches, and that it has nothing to end.

use super::tests::bodies_named;

/// `ref` names a part of the value that the action makes, and the value ends whole after the action.
/// REQ-CG-0113, REQ-CLEAN-0107
#[test]
fn a_view_of_a_part_of_a_new_value_reaches_into_its_owner() {
    let source = r#"
struct Tag { n: Int, } struct Page { erg tag: Tag, } perform Drop for Tag { verb drop(ins self: Tag) {} }
verb page(erg n: Int) -> Page { return Page { tag: Tag { n: n, }, }; }
verb seen(abs tag: Tag) -> Int { return tag.n; }
verb look() -> Int { return seen(tag: abs (ref page(n: 1)).tag); }
verb name(abs page: Page) { ref page.tag; }
"#;
    assert_eq!(
        bodies_named(&["look", "name"], source),
        r#"
body look
    _0: result, Int
    _1: temporary, erg <root>::Page
block 0:
    storage _1
    _1 = call <root>::page(1: Int), go to block 1
block 1:
    _0 = call <root>::seen(abs observe _1.tag), go to block 2
block 2:
    end _1    # of the end of a scope
    no storage _1    # of the end of a scope
    return
body name
    _0: parameter page, abs <root>::Page
    _1: temporary, abs <root>::Tag
block 0:
    storage _1
    _1 = observe _0.tag
    no storage _1    # of the end of a scope
    return    # of the end of a scope
"#
        .trim_start()
    );
}

/// A view that lasts for the turn and is made on one path only has nothing to end, so the paths
/// agree where they meet.
/// REQ-CG-0112, REQ-CG-0113
#[test]
fn the_paths_agree_on_a_view_that_one_of_them_makes() {
    let source = r#"
verb size(abs part: Option[abs Buffer]) -> Int { return case part { Option.Some(_) => 1, _ => 0, }; }
verb looked(abs page: Buffer, erg n: Int) -> Int {
    erg part = Option[abs Buffer].None;
    if n == 1 { part = Option[abs Buffer].Some(raw_slice(buffer: abs page, start: 0, length: n)); }
    return size(part: abs part);
}
"#;
    assert_eq!(
        bodies_named(&["looked"], source),
        r#"
body looked
    _0: result, Int
    _1: parameter page, abs Buffer
    _2: parameter n, Int
    _3: binding part, erg Option[abs Buffer]
    _4: temporary, Bool
    _5: temporary, abs Buffer
block 0:
    storage _5
    storage _3
    _3 = Option[abs Buffer] variant 1()
    storage _4
    _4 = _2 == 1: Int
    if _4 go to block 1, otherwise block 2    # of a choice
block 1:
    _5 = call raw_slice(abs observe _1, 0: Int, _2), go to block 3
block 2:
    no storage _4    # of the end of a scope
    _0 = call <root>::size(abs observe _3), go to block 4
block 3:
    _3 = Option[abs Buffer] variant 0(0: observe _5)
    go to block 2    # of a choice
block 4:
    no storage _3    # of the end of a scope
    no storage _5    # of the end of a scope
    return
"#
        .trim_start()
    );
}
