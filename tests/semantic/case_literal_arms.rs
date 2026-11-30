//! Bug #150: an arm of a `case` value whose tail is an unsuffixed integer
//! literal takes the integer type the `case` is declared to produce
//! (ADR-0119), also when another arm is an `if` value of such literals. The
//! arms were joined as `u8` and `Int`, and `check` reported `E1025`.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// The code of the first diagnostic for `source`, or `None` when it passes.
fn error_code(source: &str) -> Option<String> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    analyze(&program)
        .err()
        .map(|error| actus::diagnostics::semantic_diagnostic(&error).code().to_owned())
}

fn main_with(body: &str) -> String {
    format!("verb main() -> Int {{ erg c: Int = 0; erg w: u16 = 4; {body} return 0; }}")
}

/// BUG-0150
#[test]
fn an_if_of_literals_in_a_case_arm_takes_the_declared_type_of_the_case() {
    for (label, arms) in [
        ("if first", "0 => if c == 1 { 8 } else { 9 }, _ => 1,"),
        ("if last", "0 => 1, _ => if c == 1 { 8 } else { 9 },"),
        ("if in both", "0 => if c == 1 { 8 } else { 9 }, _ => if c == 2 { 3 } else { 4 },"),
        ("else if chain", "0 => if c == 1 { 8 } else if c == 2 { 7 } else { 9 }, _ => 1,"),
        ("if in if", "0 => if c == 1 { if c == 2 { 7 } else { 8 } } else { 9 }, _ => 1,"),
        ("case in arm", "0 => case c { 0 => 8, _ => 9, }, _ => 1,"),
        ("if in case in arm", "0 => case c { 0 => if c == 1 { 8 } else { 9 }, _ => 2, }, _ => 1,"),
    ] {
        let source = main_with(&format!("erg x: u8 = case c {{ {arms} }};"));
        assert_eq!(error_code(&source), None, "{label}: {source}");
    }
}

/// BUG-0150
#[test]
fn a_case_with_literal_arms_takes_the_declared_type_in_every_position() {
    let case = "case c { 0 => if c == 1 { 8 } else { 9 }, _ => 1, }";
    for (label, source) in [
        ("binding", format!("erg x: u8 = {case};")),
        ("struct field", format!("erg s = S {{ a: {case}, }};")),
        ("payload", format!("erg o = Option[u8].Some({case}); drop(o);")),
        ("argument", format!("erg r: u8 = take(a: {case});")),
        ("operand", format!("erg x: u8 = 1u8 + {case};")),
        ("returned", "erg r: u8 = give(c: abs c);".to_owned()),
    ] {
        let source = format!(
            "struct S {{ a: u8, }} verb take(erg a: u8) -> u8 {{ return a; }} \
verb give(abs c: Int) -> u8 {{ return {case}; }} {}",
            main_with(&source)
        );
        assert_eq!(error_code(&source), None, "{label}: {source}");
    }
}

/// BUG-0150
#[test]
fn a_case_arm_of_another_integer_type_is_still_a_mismatch() {
    for (label, arms) in [
        ("typed binding", "0 => if c == 1 { 8 } else { 9 }, _ => w,"),
        ("suffixed literal", "0 => if c == 1 { 8 } else { 9 }, _ => 1u16,"),
        ("suffixed literal first", "0 => 1u16, _ => if c == 1 { 8 } else { 9 },"),
        ("suffixed if branch", "0 => if c == 1 { 8u16 } else { 9 }, _ => 1,"),
        ("literal and typed binding", "0 => 8, _ => w,"),
    ] {
        let source = main_with(&format!("erg x: u8 = case c {{ {arms} }};"));
        assert_eq!(error_code(&source).as_deref(), Some("E1025"), "{label}: {source}");
    }
}
