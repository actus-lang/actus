//! A field and an element judge a value by the type that the value has (ADR-0148). An `Int` field
//! took a computed value of any integer type, and an element any cast or suffixed literal.
use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Holder { n: PLACE, } const LIMIT: TYPE = 4TYPE; \
     verb make(erg c: Int) -> TYPE { return c as TYPE; } ";

/// What a place can receive, with `c: Int` and `s: TYPE`.
const VALUES: [&str; 9] = [
    "5TYPE",
    "(1 as TYPE)",
    "s",
    "s + s",
    "s + 1",
    "~s",
    "make(c: c)",
    "if c == 1 { s } else { make(c: c) }",
    "case c { 1 => s + s, _ => s, }",
];

/// A literal, a field assignment and an element that receive the value.
const PLACES: [(&str, &str); 3] = [
    ("erg h = Holder { n: VALUE, };", "E1033"),
    ("erg h = Holder { n: 0, }; h.n = VALUE;", "E1033"),
    ("erg all = Array[PLACE, 2](); all[0] = VALUE;", "E1087"),
];

fn program(place: &str, ty: &str, body: &str, value: &str) -> String {
    let source = format!(
        "{PRELUDE} verb store(erg c: Int, erg s: TYPE) -> Int {{ {body} return 0; }} \
         verb main() -> Int {{ return store(c: 1, s: 2TYPE); }}"
    );
    source.replace("VALUE", value).replace("PLACE", place).replace("TYPE", ty)
}

/// REQ-TYPE-0069
#[test]
fn a_field_and_an_element_take_no_value_of_another_integer_type() {
    for (place, ty) in
        [("Int", "u8"), ("Int", "i64"), ("u8", "u16"), ("u64", "u8"), ("Usize", "u64")]
    {
        for (body, code) in PLACES {
            for value in VALUES {
                let source = program(place, ty, body, value);
                assert_outcome(&source, &source, code);
            }
        }
    }
}

/// REQ-TYPE-0069
#[test]
fn a_field_and_an_element_take_their_own_type_and_a_literal_that_names_none() {
    for ty in ["u8", "u16", "u64", "i32"] {
        for (body, _) in PLACES {
            for value in VALUES.into_iter().chain(["5", "(5)", "LIMIT"]) {
                let source = program(ty, ty, body, value);
                assert_outcome(&source, &source, "accepted");
            }
            for value in ["s as Int", "(s + s) as Int", "5", "-5", "c + 1", "~5"] {
                let source = program("Int", ty, body, value);
                assert_outcome(&source, &source, "accepted");
            }
        }
    }
}
