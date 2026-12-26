//! The place of a compound assignment: it is judged once, as one path, and before the value and
//! the operator (ADR-0148).
use crate::explicit_receiver_parity::assert_outcome;

const DECLARATIONS: &str = "struct Point { n: u8, } struct Line { erg from: Point, erg note: Buffer, } \
    verb take(dat p: Point) { } verb keep(dat b: Buffer) { } verb count(dat b: Buffer) -> Int { return 0; }";

fn assert_statement(label: &str, statement: &str, expected: &str) {
    let source = format!(
        "{DECLARATIONS} verb act(abs seen: Point, erg p: Point, erg line: Line, erg wide: u16, \
         dat b: Buffer) {{ erg points = Array[Point, 2](); erg xs = Array[Int, 2](); {statement} }} \
         verb main() -> Int {{ return 0; }}"
    );
    assert_outcome(label, &source, expected);
}

/// A place that may not be written, or whose owner has left, is reported before the operator, and
/// so is a fault inside the value.
/// REQ-CG-0083
#[test]
fn a_compound_assignment_judges_the_place_the_value_and_then_the_operator() {
    for (label, statement, expected) in [
        ("observed field", "seen.n += wide;", "E1034"),
        ("observed field, conditional", "seen.n += if true { wide } else { wide };", "E1034"),
        ("moved owner", "take(p: dat p); p.n += wide;", "E1005"),
        ("moved field", "take(p: dat line.from); line.from.n += wide;", "E1005"),
        ("unknown field", "p.m += wide;", "E1031"),
        ("index of no integer", "xs[\"a\"] += wide;", "E1084"),
        ("index out of the array", "xs[2] += wide;", "E1085"),
        ("fault in the value", "p.n += \"a\" as u16;", "E1090"),
        ("field and operand of two types", "p.n += wide;", "E1140"),
        ("element and operand of two types", "xs[0] += wide;", "E1140"),
        ("a value that is no number", "p.n += b;", "E1025"),
    ] {
        assert_statement(label, statement, expected);
    }
}

/// Another field of the owner may have left, and an index in the path hands its owner over once.
/// REQ-CG-0083
#[test]
fn a_path_is_judged_by_the_participant_that_it_names() {
    for (label, statement) in [
        ("field beside one that left", "keep(b: dat line.note); line.from.n += 1;"),
        ("read beside one that left", "keep(b: dat line.note); erg n = line.from.n;"),
        ("index of an element's field", "points[count(b: dat b)].n += 1;"),
        ("index of an element", "xs[count(b: dat b)] += 1;"),
        ("index of a read", "erg n = points[count(b: dat b)].n;"),
    ] {
        assert_statement(label, statement, "accepted");
    }
}

/// A type parameter with the name of a struct has no field of it.
/// REQ-TYPE-0081
#[test]
fn a_type_parameter_with_the_name_of_a_struct_has_no_fields() {
    for (label, body, expected) in [
        ("struct", "verb look(abs x: Point) -> u8 { return x.n; }", "accepted"),
        ("parameter", "verb look[Point](abs x: Point) -> u8 { return x.n; }", "E1031"),
        ("assignment", "verb look[Point](ins x: Point) { x.n = 1; }", "E1034"),
        ("compound", "verb look[Point](ins x: Point) { x.n += 1; }", "E1034"),
    ] {
        let source = format!("struct Point {{ n: u8, }} {body} verb main() -> Int {{ return 0; }}");
        assert_outcome(label, &source, expected);
    }
}
