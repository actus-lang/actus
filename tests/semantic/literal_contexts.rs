//! Bugs #86 and #87: an unsuffixed integer literal takes the integer type of
//! the struct field, enum payload, parameter, element or declared `if` and
//! `case` value it is placed in (ADR-0119), and keeps the range check.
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

fn assert_accepted(source: &str) {
    assert_eq!(error_code(source), None, "{source}");
}

fn assert_rejected(source: &str, code: &str) {
    assert_eq!(error_code(source).as_deref(), Some(code), "{source}");
}

/// The code of the diagnostic for a literal that does not fit its type.
const OUT_OF_RANGE: &str = "E1068";

#[test]
fn a_literal_takes_the_type_of_a_struct_field_initializer() {
    for (field_type, literal) in [("u8", "1"), ("Usize", "2"), ("i16", "-3"), ("u64", "7")] {
        assert_accepted(&format!(
            "struct S {{ a: {field_type}, }} verb main() -> Int {{ erg s = S {{ a: {literal}, }}; return 0; }}"
        ));
    }
}

#[test]
fn a_literal_takes_the_type_of_a_field_assignment() {
    for (field_type, literal) in [("u8", "3"), ("Usize", "4"), ("i8", "-5")] {
        assert_accepted(&format!(
            "struct S {{ a: {field_type}, }} verb main() -> Int {{ erg s = S {{ a: 0, }}; s.a = {literal}; return 0; }}"
        ));
    }
}

#[test]
fn a_literal_takes_the_type_of_an_array_element_assignment() {
    assert_accepted(
        "verb main() -> Int { erg values: Array[u8, 2] = Array[u8, 2](); values[1] = 5; return 0; }",
    );
}

#[test]
fn a_literal_takes_the_type_of_an_enum_payload() {
    assert_accepted(
        "enum E { V(u8), W { n: Usize, }, } verb main() -> Int { erg e = E.V(1); erg w = E.W(n: 2); return 0; }",
    );
    assert_accepted("verb main() -> Int { erg o = Option[u8].Some(2); drop(o); return 0; }");
    assert_accepted("verb main() -> Int { erg r = Result[u8, Int].Ok(4); drop(r); return 0; }");
}

#[test]
fn a_literal_takes_the_type_of_a_fixed_width_parameter() {
    assert_accepted(
        "verb take(erg a: u8, erg n: Usize, erg c: i16) -> Int { return 0; } verb main() -> Int { return take(a: 1, n: 2, c: -3); }",
    );
}

#[test]
fn a_literal_that_does_not_fit_the_field_or_payload_is_out_of_range() {
    assert_rejected(
        "struct S { a: u8, } verb main() -> Int { erg s = S { a: 300, }; return 0; }",
        OUT_OF_RANGE,
    );
    assert_rejected(
        "struct S { a: u8, } verb main() -> Int { erg s = S { a: 0, }; s.a = 256; return 0; }",
        OUT_OF_RANGE,
    );
    assert_rejected(
        "enum E { V(u8), } verb main() -> Int { erg e = E.V(300); return 0; }",
        OUT_OF_RANGE,
    );
    assert_rejected(
        "struct S { n: Usize, } verb main() -> Int { erg s = S { n: -1, }; return 0; }",
        OUT_OF_RANGE,
    );
}

#[test]
fn a_literal_with_another_suffix_stays_a_type_mismatch() {
    assert_rejected(
        "struct S { a: u8, } verb main() -> Int { erg s = S { a: 1u16, }; return 0; }",
        "E1033",
    );
    assert_rejected(
        "struct S { a: u8, } verb main() -> Int { erg s = S { a: 0, }; s.a = 1u16; return 0; }",
        "E1033",
    );
    assert_rejected(
        "enum E { V(u8), } verb main() -> Int { erg e = E.V(1u16); return 0; }",
        "E1043",
    );
}

#[test]
fn an_int_value_is_not_a_literal_and_stays_a_type_mismatch() {
    assert_rejected(
        "struct S { a: u8, } verb main() -> Int { erg n: Int = 1; erg s = S { a: n, }; return 0; }",
        "E1033",
    );
    assert_rejected(
        "enum E { V(u8), } verb main() -> Int { erg n: Int = 1; erg e = E.V(n); return 0; }",
        "E1043",
    );
}

#[test]
fn an_if_value_types_its_literal_arms_by_the_declared_type() {
    for declared in ["u8", "Usize", "i16"] {
        assert_accepted(&format!(
            "verb main() -> Int {{ erg c: Bool = true; erg a: {declared} = if c {{ 1 }} else {{ 2 }}; return 0; }}"
        ));
    }
    assert_accepted(
        "verb main() -> Int { erg c: Bool = true; erg a: u8 = if c { 1 } else if c { 2 } else { 3 }; return 0; }",
    );
    assert_accepted(
        "verb main() -> Int { erg c: Bool = true; erg a: i16 = if c { -1 } else { 2 }; return 0; }",
    );
}

#[test]
fn an_if_value_with_arms_of_different_types_stays_rejected() {
    assert_rejected(
        "verb main() -> Int { erg c: Bool = true; erg a: u8 = if c { 1u8 } else { 2u16 }; return 0; }",
        "E1025",
    );
    assert_rejected(
        "verb main() -> Int { erg c: Bool = true; erg a: u8 = if c { 1u16 } else { 2u16 }; return 0; }",
        "E1027",
    );
    assert_rejected(
        "verb main() -> Int { erg c: Bool = true; erg n: Int = 1; erg a: u8 = if c { 1 } else { n }; return 0; }",
        "E1025",
    );
}

#[test]
fn an_if_value_arm_that_does_not_fit_the_declared_type_is_out_of_range() {
    assert_rejected(
        "verb main() -> Int { erg c: Bool = true; erg a: u8 = if c { 1 } else { 300 }; return 0; }",
        OUT_OF_RANGE,
    );
}

#[test]
fn a_case_value_types_its_literal_arms_by_the_declared_type() {
    assert_accepted(
        "verb main() -> Int { erg n: Int = 1; erg a: u8 = case n { 1 => 5, _ => 6, }; return 0; }",
    );
    assert_rejected(
        "verb main() -> Int { erg n: Int = 1; erg a: u8 = case n { 1 => 5, _ => 300, }; return 0; }",
        OUT_OF_RANGE,
    );
}

/// Issue #354: a `Buffer` length with an integer suffix is rejected with `E1021`, as an owner of
/// that type is; an unsuffixed literal is still an `Int` length and is accepted.
#[test]
fn buffer_length_literal_with_integer_suffix_is_rejected() {
    assert_rejected(
        "verb main() -> Int { erg b = Buffer[4u8]; drop(b); return 0; }",
        "E1021",
    );
    assert_accepted("verb main() -> Int { erg b = Buffer[4]; drop(b); return 0; }");
}

#[test]
fn an_if_value_without_a_declared_type_stays_an_int() {
    assert_rejected(
        "verb main() -> Int { erg c: Bool = true; erg a = if c { 1 } else { 2 }; erg b: u8 = a; return 0; }",
        "E1027",
    );
}
