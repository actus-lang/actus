//! What a call observes in a value that nobody holds stays a part of it: an element of the value that
//! a conditional chooses (REQ-OWN-0139 in ADR-0133), and a buffer for `buffer_length` and `crc32`
//! (REQ-OWN-0140 in ADR-0129).
use crate::explicit_receiver_parity::assert_outcome;

const DECLARED: &str = "enum Fault { Bad, } struct Tag { n: Int, } \
struct Row { erg tag: Tag, erg b: Buffer, plain: Tag, n: Int, } \
struct Shelf { erg rows: Array[Row, 2], erg row: Row, } struct Seen { abs r: Row, } \
perform Drop for Row { verb drop(ins self: Row) { } } \
verb row(erg n: Int) -> Row { return Row { tag: Tag { n: n, }, b: Buffer[n], \
plain: Tag { n: n, }, n: n, }; } \
verb rows() -> Array[Row, 2] { erg a = Array[Row, 2](); a[0] = row(n: 1); a[1] = row(n: 2); \
return a; } \
verb ints() -> Array[Int, 2] { return Array[Int, 2](); } \
verb shelf() -> Shelf { return Shelf { rows: rows(), row: row(n: 3), }; } \
verb bytes() -> Buffer { return Buffer[4]; } \
verb ask(erg n: Int) -> Result[Int, Fault] { return Ok(n); } \
verb look(abs r: Row) -> Int { return r.n; } verb tag(abs t: Tag) -> Int { return t.n; } \
verb number(abs n: Int) -> Int { return n; } verb any[T](abs x: T) -> Int { return 1; } \
verb view(abs r: Row) -> abs Buffer { return r.b; } verb eat(dat r: Row) {} ";

fn assert_all(expected: &str, bodies: &[&str]) {
    for body in bodies {
        let source = format!(
            "{DECLARED}verb go(erg k: Int) -> Result[Int, Fault] {{ erg p = rows(); erg q = rows(); \
             erg whole = Buffer[2]; {body} return Ok(k); }} verb main() {{ }}"
        );
        assert_outcome(body, &source, expected);
    }
}

/// REQ-OWN-0139
/// GitHub issue #420
#[test]
fn a_call_observes_an_element_of_the_value_that_a_conditional_chooses() {
    for chosen in [
        "(if k > 1 { rows() } else { rows() })",
        "(case k { 1 => rows(), _ => rows(), })",
        "(case k { 1 => { rows(); }, _ => { erg w = rows(); w; }, })",
        "(if k > 1 { p } else { q })",
        "(if k > 1 { p } else if k > 0 { q } else { p })",
        "(if k > 1 { if k > 2 { rows() } else { rows() } } else { rows() })",
        "(if k > 1 { shelf() } else { shelf() }).rows",
        "(if k > 1 { rows() } else { return Ok(3); })",
    ] {
        for use_of_it in [
            "erg n = look(r: abs @[1]);",
            "erg n = look(r: abs @[k - 1]);",
            "erg n = look(r: abs @[if k > 5 { return Ok(9); } else { 1 }]);",
            "erg n = tag(t: abs @[1].tag) + tag(t: abs @[0].plain);",
            "erg n = any[Row](x: abs @[1]);",
            "if look(r: abs @[1]) > 1 { return Ok(2); }",
            "erg n = k > 1 && look(r: abs @[1]) > 1;",
            "erg n = if k > 1 { look(r: abs @[1]) } else { 0 };",
            "erg n = buffer_length(buffer: abs @[1].b);",
            "erg n = crc32(buffer: abs @[1].b, start: 0, end: 1);",
        ] {
            let body = format!("{} erg t = look(r: abs p[0]);", use_of_it.replace('@', chosen));
            assert_all("accepted", &[&body]);
        }
    }
}

/// REQ-OWN-0139, REQ-OWN-0032, REQ-VIEW-0127
/// GitHub issue #420
#[test]
fn no_element_leaves_the_value_that_is_chosen() {
    assert_all(
        "E1010",
        &[
            "eat(r: dat (if k > 1 { rows() } else { rows() })[1]);",
            "erg r = (if k > 1 { rows() } else { rows() })[1];",
            "abs r = ref (if k > 1 { rows() } else { rows() })[1];",
            "erg n = look(r: abs (if k > 1 { p } else { rows() })[1]);",
            "erg n = look(r: abs (case k { 1 => rows(), _ => q, })[1]);",
        ],
    );
    assert_all("E1016", &["abs v = ref view(r: abs (if k > 1 { rows() } else { rows() })[1]);"]);
}

/// A number is read in the arm, so its arms may differ in who holds the value.
/// REQ-OWN-0139, REQ-CG-0036
/// GitHub issue #420
#[test]
fn a_number_of_the_value_that_is_chosen_is_read_in_its_arm() {
    assert_all(
        "accepted",
        &[
            "erg own = ints(); erg n = number(n: abs (if k > 1 { own } else { ints() })[1]);",
            "erg own = ints(); erg n = any[Int](x: abs (if k > 1 { own } else { ints() })[1]);",
            "erg n = number(n: abs (if k > 1 { p } else { rows() })[1].n);",
        ],
    );
}

/// REQ-OWN-0140
/// GitHub issue #421
#[test]
fn an_action_on_a_buffer_observes_a_new_one() {
    for buffer in [
        "Buffer[3]",
        "Buffer[k]",
        "bytes()",
        "row(n: 1).b",
        "rows()[1].b",
        "shelf().row.b",
        "shelf().rows[k - 1].b",
        "rows()[if k > 5 { return Ok(9); } else { 1 }].b",
        "whole",
    ] {
        for action in [
            "erg n = buffer_length(buffer: abs @);",
            "erg n = crc32(buffer: abs @, start: 0, end: 1);",
            "erg n = crc32(buffer: abs @, start: 0, end: if k > 5 { return Ok(9); } else { 1 });",
            "erg n = buffer_length(buffer: abs @) + ask(n: 1)?;",
            "if buffer_length(buffer: abs @) > 1 { return Ok(1); }",
        ] {
            assert_all("accepted", &[&action.replace('@', buffer)]);
        }
    }
    assert_all(
        "E1021",
        &[
            "erg n = buffer_length(buffer: abs row(n: 1).tag);",
            "erg n = crc32_matches(buffer: abs Buffer[3], start: 0, end: 1, expected: 1);",
        ],
    );
    assert_all(
        "E1016",
        &[
            "erg n = buffer_length(buffer: Buffer[3]);",
            "erg n = buffer_length(buffer: rows()[1].b);",
            "erg n = crc32(buffer: Buffer[3], start: 0, end: 1);",
            "erg n = buffer_length(buffer: rows()[if k > 5 { return Ok(9); } else { 1 }].b);",
        ],
    );
}
