//! What a verb that declares `-> Int` hands to its caller is an `Int` (ADR-0152). A value of
//! another integer type was accepted there and ended the program when it did not fit.
use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Part { v: TYPE, } const LIMIT: TYPE = 4TYPE; \
verb make(erg c: Int) -> TYPE { return c as TYPE; } ";

/// What a body can return, as statements of a verb with `c: Int` and `x: TYPE`.
const VALUES: [&str; 10] = [
    "return x;",
    "return 5TYPE;",
    "return make(c: c);",
    "return x + 1;",
    "return LIMIT;",
    "erg part = Part { v: x, }; return part.v;",
    "erg all = Array[TYPE, 2](); return all[0];",
    "abs view = ref x; return view;",
    "return if c == 1 { x } else { make(c: c) };",
    "return case c { 1 => { x; }, _ => { make(c: c); }, };",
];

fn verb(ty: &str, body: &str) -> String {
    let prelude = PRELUDE.replace("TYPE", ty);
    let body = body.replace("TYPE", ty);
    format!(
        "{prelude}verb size(erg c: Int, erg x: {ty}) -> Int {{ {body} }} \
         verb main() -> Int {{ return size(c: 1, x: 2{ty}); }}"
    )
}

/// REQ-OWN-0120
#[test]
fn a_verb_that_declares_an_int_hands_over_no_other_integer_type() {
    for ty in ["u8", "u16", "u32", "u64", "i8", "i32", "i64", "u128"] {
        for body in VALUES {
            let source = verb(ty, body);
            assert_outcome(&source, &source, "E1026");
        }
    }
}

/// The verb writes the conversion, or a literal without a suffix, which names no type.
/// REQ-OWN-0120
#[test]
fn a_written_conversion_or_an_unsuffixed_literal_is_the_int_of_the_result() {
    for ty in ["u8", "u16", "u32", "u64", "i8", "i32", "i64", "u128"] {
        for body in [
            "return x as Int;",
            "return (x + 1) as Int;",
            "return make(c: c) as Int;",
            "return LIMIT as Int;",
            "return 5;",
            "return -(5);",
            "return case c { 1 => x as Int, _ => 9, };",
        ] {
            let source = verb(ty, body);
            assert_outcome(&source, &source, "accepted");
        }
    }
}
