//! What a verb hands to its caller has the numeric type that its signature declares (ADR-0152). A
//! value of another integer type was accepted there and ended the program when it did not fit.
use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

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

/// Every numeric result is judged like an `Int` one, wherever the verb writes the value.
/// REQ-OWN-0120
#[test]
fn a_verb_hands_over_no_value_of_another_numeric_type() {
    for (declared, written) in
        [("u8", "5u16"), ("u16", "5u8"), ("i64", "5i32"), ("Usize", "5u64"), ("f32", "1.5f64")]
    {
        for returned in [
            format!("return {written};"),
            format!("return if c == 1 {{ {written} }} else {{ {written} }};"),
            format!("return case c {{ 1 => {{ {written}; }}, _ => {written}, }};"),
        ] {
            for source in [
                format!("verb f(erg c: Int) -> {declared} {{ {returned} }}"),
                format!(
                    "struct Part {{ n: Int, }} role Reads {{ verb read(abs self: Self, erg c: Int) \
                     -> {declared}; }} perform Reads for Part {{ verb read(abs self: Part, erg c: \
                     Int) -> {declared} {{ {returned} }} }}"
                ),
            ] {
                let source = format!("{source} verb main() -> Int {{ return 0; }}");
                assert_outcome(&source, &source, "E1026");
            }
        }
    }
    for (declared, written) in [
        ("u8", "5u8"),
        ("u8", "5"),
        ("i64", "-5"),
        ("Usize", "5"),
        ("f32", "1.5"),
        ("f32", "1.5f32"),
    ] {
        let source = format!(
            "verb f() -> {declared} {{ return {written}; }} verb main() -> Int {{ return 0; }}"
        );
        assert_outcome(&source, &source, "accepted");
    }
}

/// The payload that `?` takes out of a `Result` and `return` hands to the caller has the type of
/// the payload that the signature names. It was read as that type, so the `u16` 300 became the
/// `u8` 44.
/// REQ-OWN-0120
#[test]
fn a_returned_try_hands_over_the_payload_that_the_signature_names() {
    let program = |declared: &str, held: &str| {
        format!(
            "enum Fault {{ Failed, }} \
             verb make(dat given: Result[{held}, Fault]) -> Result[{declared}, Fault] {{ \
             return given?; }} verb main() -> Int {{ return 0; }}"
        )
    };
    let numeric = ["Int", "u8", "u16", "i32", "Usize", "f32", "f64"];
    for declared in numeric {
        for held in numeric {
            let source = program(declared, held);
            let outcome = if declared == held { "accepted" } else { "E1026" };
            assert_outcome(&source, &source, outcome);
        }
    }
    let (tokens, _) = scan(&program("u8", "u16"));
    let error =
        analyze(&parse(tokens).expect("the source parses")).expect_err("a `u16` is no `u8`");
    let message = semantic_diagnostic(&error).message().to_owned();
    assert_eq!(message, "return type mismatch: expected `u8`, found `u16`");
}
