//! The bodies that calls mean, by their text.

use super::tests::bodies_named;

/// REQ-CG-0106, REQ-CG-0107
#[test]
fn arguments_are_evaluated_as_they_are_written_and_take_part_as_the_callee_declares() {
    let source = r#"
struct Page { erg size: Int, }
verb say(erg n: Int) -> Int { println(int: n); return n; }
verb kept(erg number: Int, dat page: Page) -> Page { return page; }
verb ordered(dat page: Page, erg n: Int) -> Page { return kept(page: dat page, number: say(n: n)); }
"#;
    let expected = r#"
body ordered
    _0: result, erg <root>::Page
    _1: parameter page, dat <root>::Page
    _2: parameter n, Int
    _3: temporary, Int
block 0:
    storage _3
    _3 = call <root>::say(_2), go to block 1
block 1:
    _0 = call <root>::kept(_3, dat hand over _1), go to block 2
block 2:
    no storage _3    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["ordered"], source), expected.trim_start());
}

/// REQ-CG-0106
#[test]
fn a_participant_waits_for_the_action_with_the_number_of_its_element() {
    let source = r#"
verb set(ins number: Int, erg to: Int) { number = to; }
verb share(ins cells: Array[Int, 4], erg by: Int) { set(number: ins cells[by], to: 1 / by); }
"#;
    let expected = r#"
body share
    _0: parameter cells, ins Array[Int, 4]
    _1: parameter by, Int
    _2: temporary, Int
    _3: temporary, Int
block 0:
    storage _2
    _2 = _1
    storage _3
    _3 = 1: Int / _1
    call <root>::set(ins lend _0[_2], _3), go to block 1
block 1:
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["share"], source), expected.trim_start());
}

/// REQ-CG-0106
#[test]
fn a_compound_assignment_reads_what_it_changes_first() {
    let source = r#"
verb grow(ins number: Int) -> Int { number += 10; return 1; }
verb grown() -> Int {
    erg number = 1;
    number += grow(number: ins number);
    return number;
}
"#;
    let expected = r#"
body grown
    _0: result, Int
    _1: binding number, Int
    _2: temporary, Int
    _3: temporary, Int
block 0:
    storage _1
    _1 = 1: Int
    storage _2
    _2 = _1
    storage _3
    _3 = call <root>::grow(ins lend _1), go to block 1
block 1:
    _1 = _2 + _3
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    _0 = _1
    no storage _1    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["grown"], source), expected.trim_start());
}

/// REQ-CG-0091, REQ-CG-0107
#[test]
fn a_method_belongs_to_the_type_that_performs_it_or_to_the_bound() {
    let source = r#"
struct Page { erg size: Int, }
role Sized { verb size(abs self: Self) -> Int; }
perform Sized for Page { verb size(abs self: Page) -> Int { return self.size; } }
verb one(abs page: Page) -> Int { return size(self: abs page); }
verb any[T: Sized](abs value: T) -> Int { return size(self: abs value); }
verb both(abs page: Page) -> Int { return any(value: abs page); }
"#;
    let expected = r#"
body one
    _0: result, Int
    _1: parameter page, abs <root>::Page
block 0:
    _0 = call <root>::Page.size(abs observe _1), go to block 1
block 1:
    return
body any
    _0: result, Int
    _1: parameter value, abs T
block 0:
    _0 = call T.size(abs observe _1), go to block 1
block 1:
    return
body both
    _0: result, Int
    _1: parameter page, abs <root>::Page
block 0:
    _0 = call <root>::any[<root>::Page](abs observe _1), go to block 1
block 1:
    return
"#;
    assert_eq!(bodies_named(&["one", "any", "both"], source), expected.trim_start());
}

/// REQ-CG-0107
#[test]
fn a_dynamic_participant_acts_by_its_own_type() {
    let source = r#"
struct Page { erg size: Int, }
role Sized { verb size(abs self: Self) -> Int; }
perform Sized for Page { verb size(abs self: Page) -> Int { return self.size; } }
verb seen(abs value: dynamic Sized) -> Int { return size(self: abs value); }
verb given(abs page: Page) -> Int { return seen(value: abs page); }
"#;
    let expected = r#"
body seen
    _0: result, Int
    _1: parameter value, abs <root>::Sized
block 0:
    _0 = call dynamic size(abs observe _1), go to block 1
block 1:
    return
body given
    _0: result, Int
    _1: parameter page, abs <root>::Page
block 0:
    _0 = call <root>::seen(dynamic abs observe _1), go to block 1
block 1:
    return
"#;
    assert_eq!(bodies_named(&["seen", "given"], source), expected.trim_start());
}

/// REQ-CG-0085, REQ-CG-0107
#[test]
fn a_view_that_a_call_gives_is_held_as_a_view() {
    let source = r#"
struct Page { erg text: Buffer, }
verb text(abs page: Page) -> abs Buffer { return page.text; }
verb length(abs page: Page) -> Int {
    abs seen = ref text(page: abs page);
    return buffer_length(buffer: abs seen);
}
"#;
    let expected = r#"
body length
    _0: result, Int
    _1: parameter page, abs <root>::Page
    _2: temporary, abs Buffer
    _3: binding seen, abs Buffer
block 0:
    storage _2
    _2 = call <root>::text(abs observe _1), go to block 1
block 1:
    storage _3
    _3 = observe _2
    _0 = call buffer_length(abs observe _3), go to block 2
block 2:
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["length"], source), expected.trim_start());
}

/// REQ-CG-0107, REQ-STD-0020
#[test]
fn the_contents_of_a_box_take_part_where_their_type_is_declared() {
    let source = r#"
verb twice(abs number: Int) -> Int { return number * 2; }
verb raise(ins number: Int) { number += 1; }
verb raised(ins number: Boxed[Int]) -> Int {
    raise(number: ins number);
    return twice(number: abs number);
}
"#;
    let expected = r#"
body raised
    _0: result, Int
    _1: parameter number, ins Boxed[Int]
block 0:
    call <root>::raise(ins lend _1.contents), go to block 1
block 1:
    _0 = call <root>::twice(_1.contents), go to block 2
block 2:
    return
"#;
    assert_eq!(bodies_named(&["raised"], source), expected.trim_start());
}

/// REQ-CG-0107, REQ-STD-0020
#[test]
fn a_view_of_a_box_that_a_call_gives_is_a_view_of_its_contents_where_these_are_declared() {
    let source = r#"
struct Page { erg size: Int, }
struct Shelf { erg page: Boxed[Page], }
verb boxed(abs shelf: Shelf) -> abs Boxed[Page] { return shelf.page; }
verb page(abs shelf: Shelf) -> abs Page { return boxed(shelf: abs shelf); }
"#;
    let expected = r#"
body page
    _0: result, abs <root>::Page
    _1: parameter shelf, abs <root>::Shelf
    _2: temporary, abs Boxed[<root>::Page]
block 0:
    storage _2
    _2 = call <root>::boxed(abs observe _1), go to block 1
block 1:
    _0 = observe _2.contents
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(bodies_named(&["page"], source), expected.trim_start());
}

/// REQ-CG-0107
#[test]
fn a_value_that_nothing_takes_lies_in_a_temporary_and_a_drop_ends_it() {
    let source = r#"
verb made() -> Buffer { return Buffer[3]; }
verb unread() {
    made();
    drop(made());
}
"#;
    let expected = r#"
body unread
    _0: temporary, erg Buffer
    _1: temporary, erg Buffer
block 0:
    storage _0
    _0 = call <root>::made(), go to block 1
block 1:
    end _0    # of the end of a scope
    no storage _0    # of the end of a scope
    storage _1
    _1 = call <root>::made(), go to block 2
block 2:
    end _1
    no storage _1    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["unread"], source), expected.trim_start());
}

/// REQ-CG-0107
#[test]
fn an_action_of_the_language_observes_what_is_no_scalar() {
    let source = r#"
verb show(abs text: String, erg n: Int) {
    println(value: abs text);
    print(value: n);
    eprintln(format: "n = {}", int: n);
    flush();
}
"#;
    let expected = r#"
body show
    _0: parameter text, String
    _1: parameter n, Int
block 0:
    call println value(_0), go to block 1
block 1:
    call print value(_1), go to block 2
block 2:
    call eprintln format int("n = {}": String, _1), go to block 3
block 3:
    call flush(), go to block 4
block 4:
    return    # of the end of a scope
"#;
    assert_eq!(bodies_named(&["show"], source), expected.trim_start());
}

/// REQ-CG-0091, REQ-CG-0107
#[test]
fn a_c_function_is_a_callee_like_a_verb() {
    let source = r#"
unsafe extern "C" verb length(abs text: Buffer, erg most: Int) -> Int;
verb measured(abs text: Buffer) -> Int { return length(text: abs text, most: 9); }
"#;
    let expected = r#"
body measured
    _0: result, Int
    _1: parameter text, abs Buffer
block 0:
    _0 = call <root>::length(abs observe _1, 9: Int), go to block 1
block 1:
    return
"#;
    assert_eq!(bodies_named(&["measured"], source), expected.trim_start());
}

/// An array field of a pack lies nowhere as an array, so a statement that only names it observes
/// the pack.
/// REQ-CG-0076
#[test]
fn a_statement_that_names_an_array_field_observes_its_pack() {
    let source = "pack Row { erg storage: u32; layout little; fields { erg cells: Array[u5, 3] at 0; erg rest: u17 at 15; } }
verb seen(abs row: Row) { row.cells; ref row.cells; row.rest; }";
    assert_eq!(
        bodies_named(&["seen"], source),
        r#"
body seen
    _0: parameter row, abs <root>::Row
    _1: temporary, abs <root>::Row
    _2: temporary, abs <root>::Row
    _3: temporary, u17
block 0:
    storage _1
    _1 = observe _0
    no storage _1    # of the end of a scope
    storage _2
    _2 = observe _0
    no storage _2    # of the end of a scope
    storage _3
    _3 = _0.rest
    no storage _3    # of the end of a scope
    return    # of the end of a scope
"#
        .trim_start()
    );
}
