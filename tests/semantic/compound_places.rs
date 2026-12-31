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

/// The count of a shift takes part in the shift and not in the place, so every place takes the
/// counts that a binding takes, and a count that a binding does not take is the same fault.
/// GitHub issue #364
/// REQ-CG-0084
#[test]
fn a_count_of_a_shift_is_judged_by_the_shift_in_every_place() {
    let declarations = "struct Mask { n: Int, } struct Cell[T] { n: T, } struct Row { xs: Array[u16, 2], } \
        pack Word { erg storage: u32; layout little; fields { erg low: u16 at 0; erg high: Array[u8, 2] at 16; } }";
    let owners = "erg n = 1; erg mask = Mask { n: 1, }; erg cell = Cell[i64] { n: 1, }; \
        erg xs = Array[i32, 2](); erg row = Row { xs: Array[u16, 2](), }; erg bytes = Buffer[2]; \
        erg word = Word { storage: 0, };";
    for place in
        ["n", "mask.n", "cell.n", "xs[1]", "row.xs[1]", "bytes[1]", "word.low", "word.high[1]"]
    {
        for (count, expected) in [
            ("2", "accepted"),
            ("2u8", "accepted"),
            ("narrow", "accepted"),
            ("wide", "accepted"),
            ("narrow + 1", "accepted"),
            ("if narrow > 1 { narrow } else { 1u8 }", "accepted"),
            ("signed", "E1025"),
            ("\"a\"", "E1025"),
            ("200u8", "E1093"),
        ] {
            for operator in ["<<=", ">>="] {
                let source = format!(
                    "{declarations} verb act(erg narrow: u8, erg wide: Usize, erg signed: i64) {{ \
                     {owners} {place} {operator} {count}; }} verb main() -> Int {{ return 0; }}"
                );
                assert_outcome(&format!("{place} {operator} {count}"), &source, expected);
            }
        }
    }
}

/// A written count below zero is no number of places, for every form of the shift, every form of
/// the count and every type of the shifted value.
/// GitHub issue #384
/// REQ-TYPE-0088
#[test]
fn a_written_count_below_zero_is_no_count() {
    let act = |ty: &str, statement: &str| {
        format!(
            "struct Mask {{ n: {ty}, }} verb act(erg n: {ty}, erg mask: Mask) {{ {statement} }} \
             verb main() -> Int {{ return 0; }}"
        )
    };
    for ty in ["Int", "u8", "i64", "u64"] {
        for (count, expected) in [
            ("-1", "E1093"),
            ("(-1)", "E1093"),
            ("-(1)", "E1093"),
            ("-40", "E1093"),
            ("-1 as i32", "E1093"),
            ("-1i32", "E1093"),
            ("-1u8", "E1068"),
            ("7", "accepted"),
            ("7u8", "accepted"),
        ] {
            for form in ["erg m = n << C;", "erg m = n >> C;", "n <<= C;", "mask.n >>= C;"] {
                let statement = form.replace('C', &format!("({count})"));
                assert_outcome(&format!("{ty} {statement}"), &act(ty, &statement), expected);
            }
        }
    }
    assert_outcome("a sign of a sign", &act("Int", "n <<= -(-1);"), "accepted");
    assert_outcome("zero", &act("Int", "n <<= -0;"), "accepted");
    let constant = "const X: Int = 1 << -1; verb main() -> Int { return 0; }";
    assert_outcome("a constant", constant, "E1093");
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

/// An assignment asks for the state of the place that it writes: an element, a byte and a field of
/// an element are written while their owner holds them, whatever other field has left.
/// GitHub issue #367
/// REQ-CG-0083, REQ-OWN-0123
#[test]
fn a_part_that_stays_is_written_beside_one_that_left() {
    let declarations = "struct Point { n: Int, } struct Line { erg note: Buffer, erg text: Buffer, \
        xs: Array[Int, 2], points: Array[Point, 2], } struct Page { erg line: Line, erg rest: Buffer, } \
        struct Seen { abs xs: Array[Int, 2], } verb seen(abs xs: Array[Int, 2]) -> Seen { return Seen { xs: xs, }; } \
        verb eat(dat b: Buffer) -> Int { return 0; } verb end(dat l: Line) { } ";
    for (body, expected) in [
        ("@.xs[0] = 7;", "accepted"),
        ("@.xs[0] += 7;", "accepted"),
        ("@.points[1].n = 7;", "accepted"),
        ("@.points[1].n += 7;", "accepted"),
        ("@.text[0] = 7u8;", "accepted"),
        ("@.xs[eat(b: dat @.text)] = 7;", "accepted"),
        ("@.xs[0] = eat(b: dat @.text);", "accepted"),
        ("if @.xs[0] == 0 { @.xs[0] = 7; }", "accepted"),
        ("@.note[0] = 7u8;", "E1005"),
        ("@.note[0] += 7u8;", "E1005"),
        ("@.text[eat(b: dat @.text)] = 7u8;", "E1005"),
        ("@.text[0] = eat(b: dat @.text) as u8;", "E1005"),
        ("end(l: dat @); @.xs[0] = 7;", "E1005"),
        ("drop(line); @.xs[0] = 7;", "E1006"),
        ("erg s = seen(xs: abs @.xs); @.xs[0] = 7; println(int: s.xs[0]);", "E1011"),
    ] {
        for (parameter, line) in [("line: Line", "line"), ("page: Page", "page.line")] {
            let body =
                body.replace("drop(line)", &format!("drop({})", &line[..4])).replace('@', line);
            let source = format!(
                "{declarations} verb act(erg {parameter}) {{ eat(b: dat {line}.note); {body} }} \
                 verb main() -> Int {{ return 0; }}"
            );
            assert_outcome(&body, &source, expected);
        }
    }
}

/// Where every arm leaves, no value arrives at a compound assignment, so it has one verdict for
/// every number, in every place and for every operator. The operator still judges the place.
/// An expression that names a type is judged by it, also where control leaves one of its parts.
/// GitHub issue #368
/// REQ-TYPE-0077, REQ-CG-0051
#[test]
fn a_value_that_leaves_is_no_operand_of_a_compound_assignment() {
    let leaves = "if q { return 5; } else { return 6; }";
    let partly = "if q { return 5; } else { true }";
    for (number, one) in
        [("Int", "1"), ("u8", "1"), ("i64", "1"), ("Usize", "1"), ("f64", "1.5"), ("Bool", "true")]
    {
        for (value, expected) in [
            (leaves.to_owned(), "accepted"),
            ("case q { true => { return 5; }, false => { return 6; }, }".to_owned(), "accepted"),
            (partly.to_owned(), "E1025"),
        ] {
            let expected = if matches!(number, "f64" | "Bool") { "E1025" } else { expected };
            for operator in ["+=", "|=", "<<=", "%="] {
                for place in ["n", "cell.n", "xs[0]"] {
                    let source = format!(
                        "struct Cell {{ n: {number}, }} verb act(erg q: Bool) -> Int {{ \
                         erg n: {number} = {one}; erg cell = Cell {{ n: {one}, }}; \
                         erg xs = Array[{number}, 1](); {place} {operator} {value}; return 1; }} \
                         verb main() -> Int {{ return 0; }}"
                    );
                    assert_outcome(
                        &format!("{number} {place} {operator} {value}"),
                        &source,
                        expected,
                    );
                }
            }
        }
    }
    for (number, expected) in [("Int", "accepted"), ("u8", "E1140"), ("i64", "E1140")] {
        let source = format!(
            "verb same(erg n: Int) -> Int {{ return n; }} verb act(erg q: Bool) -> Int {{ \
             erg n: {number} = 1; n += same(n: {leaves}); return 1; }} \
             verb main() -> Int {{ return 0; }}"
        );
        assert_outcome(&format!("{number}, a call"), &source, expected);
    }
}
