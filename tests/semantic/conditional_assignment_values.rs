//! Bug #151: a conditional value (`if`, `case`) of unsuffixed integer literals
//! that is assigned to a place of a non-`Int` integer type takes the type of
//! the place (ADR-0119), as in a declaration. `check` reported `E1027` for
//! `x = if ...` and `E1140` for `x += if ...`.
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

const WIDTHS: [&str; 6] = ["u8", "u16", "i32", "u32", "i64", "Usize"];

const VALUES: [(&str, &str); 6] = [
    ("if", "if c == 0 { 8 } else { 1 }"),
    ("else if chain", "if c == 0 { 8 } else if c == 1 { 7 } else { 1 }"),
    ("nested if", "if c == 0 { if c == 1 { 8 } else { 9 } } else { 1 }"),
    ("case", "case c { 0 => 8, _ => 1, }"),
    ("if in case", "case c { 0 => if c == 1 { 8 } else { 9 }, _ => 1, }"),
    ("case in if", "if c == 0 { case c { 0 => 8, _ => 9, } } else { 1 }"),
];

fn program(width: &str, statement: &str) -> String {
    format!(
        "struct S {{ a: {width}, }} verb main() -> Int {{ erg c: Int = 0; \
erg x: {width} = 0; erg s = S {{ a: 0, }}; erg xs: Array[{width}, 2] = Array[{width}, 2](); \
{statement} return 0; }}"
    )
}

/// BUG-0151
#[test]
fn a_conditional_of_literals_assigned_to_a_binding_takes_its_type() {
    for width in WIDTHS {
        for (label, value) in VALUES {
            let source = program(width, &format!("x = {value};"));
            assert_eq!(error_code(&source), None, "{width} {label}: {source}");
        }
    }
}

/// BUG-0151
#[test]
fn a_conditional_of_literals_in_a_compound_assignment_takes_the_type_of_the_binding() {
    for width in WIDTHS {
        for operator in ["+=", "-=", "*="] {
            for (label, value) in VALUES {
                let source = program(width, &format!("x {operator} {value};"));
                assert_eq!(error_code(&source), None, "{width} {operator} {label}: {source}");
            }
        }
    }
}

/// BUG-0151
#[test]
fn a_conditional_of_literals_assigned_to_a_field_takes_its_type() {
    for width in WIDTHS {
        for (label, value) in VALUES {
            for statement in [format!("s.a = {value};"), format!("s.a += {value};")] {
                let source = program(width, &statement);
                assert_eq!(error_code(&source), None, "{width} {label}: {source}");
            }
        }
    }
}

/// BUG-0151
#[test]
fn a_conditional_of_literals_assigned_to_an_element_takes_its_type() {
    for width in WIDTHS {
        for (label, value) in VALUES {
            for statement in [format!("xs[0] = {value};"), format!("xs[1] -= {value};")] {
                let source = program(width, &statement);
                assert_eq!(error_code(&source), None, "{width} {label}: {source}");
            }
        }
    }
}

/// BUG-0151
#[test]
fn a_conditional_with_a_value_of_another_type_is_still_a_mismatch() {
    let source = "verb pick() -> u16 { return 1u16; } verb main() -> Int { erg c: Int = 0; \
erg w: u16 = 4; erg x: u8 = 0; erg s = S { a: 0, }; erg xs: Array[u8, 2] = Array[u8, 2](); ";
    for (label, statement, code) in [
        ("literal", "x = 1u16;", "E1027"),
        ("suffixed branch", "x = if c == 0 { 8 } else { 1u16 };", "E1025"),
        ("call branch", "x = if c == 0 { 8 } else { pick() };", "E1025"),
        ("binding branch", "x = if c == 0 { 8 } else { w };", "E1025"),
        ("case call arm", "x = case c { 0 => 8, _ => pick(), };", "E1025"),
        ("compound call branch", "x += if c == 0 { 8 } else { pick() };", "E1025"),
        ("compound binding", "x += w;", "E1140"),
        ("field call branch", "s.a = if c == 0 { 8 } else { pick() };", "E1025"),
        ("field compound call branch", "s.a += if c == 0 { 8 } else { pick() };", "E1140"),
        ("element call branch", "xs[0] = if c == 0 { 8 } else { pick() };", "E1025"),
        ("element compound call branch", "xs[0] += if c == 0 { 8 } else { pick() };", "E1140"),
        ("out of range", "x = if c == 0 { 8 } else { 300 };", "E1068"),
        ("compound out of range", "x += if c == 0 { 8 } else { 300 };", "E1068"),
    ] {
        let source = format!("struct S {{ a: u8, }} {source}{statement} return 0; }}");
        assert_eq!(error_code(&source).as_deref(), Some(code), "{label}: {source}");
    }
}
