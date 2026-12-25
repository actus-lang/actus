//! What a place is judged with when control leaves the expression in it: the type that the form
//! of the expression names. A call names its declared result and a struct value its struct.
use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Page { n: Int, b: Buffer, } \
     verb same(erg n: Int) -> Int { return n; } verb narrow(erg n: Int) -> u8 { return 3u8; } \
     verb is_one(erg n: Int) -> Bool { return n == 1; } \
     verb take(abs p: Page) -> Int { return p.n; } ";

/// Judges the body `body` of a verb with the result `result`, in which `LEAVES` stands for a
/// conditional whose arms all return `returned`.
fn assert_judged(result: &str, returned: &str, body: &str, expected: &str) {
    let leaves = format!("if c {{ return {returned}; }} else {{ return {returned}; }}");
    let body = body.replace("LEAVES", &leaves);
    let source = format!(
        "{PRELUDE} verb act(erg c: Bool) -> {result} {{ {body} }} \
         verb main() -> Int {{ return 0; }}"
    );
    assert_outcome(&source, &source, expected);
}

/// REQ-CG-0051, REQ-TYPE-0063
#[test]
fn a_place_takes_a_leaving_expression_of_its_own_type() {
    for body in [
        "erg x = same(n: LEAVES); println(int: x); return 0;",
        "erg x = same(n: (LEAVES)); drop(x); return 0;",
        "return case is_one(n: LEAVES) { true => 4, false => 5, };",
        "case is_one(n: LEAVES) { true => { return 4; }, false => { return 5; }, }; return 6;",
        "erg k: u8 = 1; k += LEAVES; return 9;",
        "erg x = LEAVES; println(int: 4); return 0;",
        "erg x: Int = LEAVES; println(int: x); return 0;",
        "erg x: Int = -(LEAVES); println(int: x); return 0;",
        "erg x = -(LEAVES); return 3;",
        "erg x: Int = 1 + (LEAVES); return 0;",
        "println(int: take(p: abs Page { n: (LEAVES), b: Buffer[4], })); return 0;",
        "erg p = Page { n: (LEAVES), b: Buffer[4], }; return p.n;",
        "erg b = Buffer[4]; erg p = Page { n: (LEAVES), b: b, }; return p.n;",
    ] {
        assert_judged("Int", "1", body, "accepted");
    }
}

/// REQ-CG-0051, REQ-TYPE-0063
#[test]
fn a_place_refuses_a_leaving_expression_of_another_type() {
    for (body, code) in [
        ("erg x: String = same(n: LEAVES); return 0;", "E1027"),
        ("erg x: String = \"a\"; x = same(n: LEAVES); return 0;", "E1027"),
        ("erg x: String = Page { n: (LEAVES), b: Buffer[4], }; return 0;", "E1027"),
        ("erg x: String = 1 + (LEAVES); return 0;", "E1025"),
        ("erg k: Int = 1; k += LEAVES; return k;", "E1025"),
        ("return narrow(n: LEAVES);", "E1026"),
        ("return (LEAVES) as u8;", "E1026"),
        ("case (LEAVES) { 1 => { return 5; }, _ => { return 6; }, }; return 9;", "E1050"),
    ] {
        assert_judged("Int", "1", body, code);
    }
    let subject = "return case (LEAVES) { 1 => { return \"c\"; }, _ => { return \"d\"; }, };";
    assert_judged("String", "\"a\"", subject, "E1048");
}

/// The owner of an expression that names no type holds nothing: it is never read.
/// REQ-CG-0051, REQ-TYPE-0063
#[test]
fn an_owner_of_an_expression_that_names_no_type_is_not_read() {
    for value in ["LEAVES", "-(LEAVES)"] {
        let body = format!("erg x = {value}; println(int: x); return 0;");
        assert_judged("Int", "1", &body, "E1141");
    }
}
