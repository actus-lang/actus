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

#[test]
fn an_if_value_without_a_declared_type_stays_an_int() {
    assert_rejected(
        "verb main() -> Int { erg c: Bool = true; erg a = if c { 1 } else { 2 }; erg b: u8 = a; return 0; }",
        "E1027",
    );
}

/// The positions that receive a value of the type `T`, with `VALUE` for the value, and the code
/// that each gives an `Int` where `T` is another integer type.
const PLACES: [(&str, &str); 14] = [
    ("erg x: T = VALUE;", "E1027"),
    ("erg x: T = 1; x = VALUE;", "E1027"),
    ("erg r = take(v: VALUE);", "E1025"),
    ("erg h = Held { v: VALUE, };", "E1033"),
    ("erg h = Held { v: 1, }; h.v = VALUE;", "E1033"),
    ("erg e = Kind.One(VALUE);", "E1043"),
    ("erg o = Option[T].Some(VALUE); drop(o);", "E1043"),
    ("erg a = Array[T, 2](); a[0] = VALUE;", "E1087"),
    ("erg x: T = w + (VALUE);", "E1140"),
    ("erg b = w == (VALUE);", "E1140"),
    ("erg x: T = if k == 0 { VALUE } else { w };", "E1025"),
    ("erg x: T = case k { 0 => VALUE, _ => w, };", "E1025"),
    ("erg x: T = case k { 0 => { VALUE; }, _ => { w; }, };", "E1025"),
    ("return VALUE;", "E1026"),
];

/// The code for `value` at `place`, whose type is `ty`.
fn code_at(place: &str, ty: &str, value: &str) -> Option<String> {
    let statements = place.replace("VALUE", value).replace('T', ty);
    error_code(&format!(
        "struct Held {{ v: {ty}, }} enum Kind {{ One({ty}), None, }} \
verb take(erg v: {ty}) -> Int {{ return 0; }} \
verb run(erg k: Int, erg w: {ty}) -> {ty} {{ {statements} return w; }} \
verb main() -> Int {{ erg r = run(k: 0, w: 1); return 0; }}"
    ))
}

/// Only the sign is part of an integer literal. A literal under another unary operator is an
/// operand of it and an `Int`, and so is the result, in every position alike.
///
/// REQ-TYPE-0065
#[test]
fn an_operator_over_a_literal_is_an_int_in_every_position() {
    for value in ["~5", "~(-5)", "-(~5)", "~~5", "-%5", "(~5)", "~300"] {
        for (place, code) in PLACES {
            for ty in ["u8", "i8", "i64", "u64", "Usize"] {
                let found = code_at(place, ty, value);
                assert_eq!(found.as_deref(), Some(code), "{ty}: {place}: {value}");
            }
            assert_eq!(code_at(place, "Int", value), None, "Int: {place}: {value}");
        }
    }
}

/// A suffix gives the operand its type, and the sign keeps the literal a literal: the least
/// value of a signed type is written with it.
///
/// REQ-TYPE-0065, REQ-CG-0055
#[test]
fn a_sign_and_a_suffix_keep_the_type_of_a_literal() {
    let minimums =
        [("i8", "-128"), ("i16", "-(32768)"), ("i32", "-2147483648"), ("Int", "-2147483648")];
    for (place, _) in PLACES {
        for ty in ["u8", "i16", "u64"] {
            assert_eq!(code_at(place, ty, &format!("~5{ty}")), None, "{ty}: {place}");
        }
        for (ty, least) in minimums {
            assert_eq!(code_at(place, ty, least), None, "{place}: {least}");
        }
        assert_eq!(code_at(place, "i8", "-129").as_deref(), Some(OUT_OF_RANGE), "{place}");
    }
}

/// A view gives no type to what it observes, so a literal after `ref` is an `Int`, wherever the
/// view is taken.
/// REQ-TYPE-0097
/// GitHub issue #400
#[test]
fn a_literal_that_a_view_observes_is_an_int() {
    for (taken, literal, code) in [
        ("abs x = ref #;", "4294967297", OUT_OF_RANGE),
        ("abs x = ref #;", "2147483648", OUT_OF_RANGE),
        ("abs x = ref #;", "-2147483649", OUT_OF_RANGE),
        ("abs x = ref #;", "(-4294967297)", OUT_OF_RANGE),
        ("abs x = ref #;", "0xFFFFFFFF", OUT_OF_RANGE),
        ("abs x = ref #;", "-(-2147483648)", "E1138"),
        ("abs x: Int = ref #;", "4294967297", OUT_OF_RANGE),
        ("abs x = ref if t { # } else { 1 };", "4294967297", OUT_OF_RANGE),
        ("abs x = ref case t { true => #, _ => 1, };", "-4294967297", OUT_OF_RANGE),
        ("for erg i in 0..2 { abs x = ref #; }", "4294967297", OUT_OF_RANGE),
        ("look(x: ref #);", "4294967297", OUT_OF_RANGE),
        ("any(x: ref #);", "4294967297", OUT_OF_RANGE),
        ("println(value: ref #);", "4294967297", OUT_OF_RANGE),
        ("abs x: i64 = ref #;", "4294967297", "E1027"),
        ("abs x: u8 = ref #;", "300", "E1027"),
        ("wide(x: ref #);", "4294967297", "E1025"),
    ] {
        let statement = taken.replace('#', literal);
        assert_rejected(&observing(&statement), code);
    }
}

/// REQ-TYPE-0097
/// GitHub issue #400
#[test]
fn a_view_observes_a_literal_that_an_int_or_its_suffix_holds() {
    for statement in [
        "abs x = ref 2147483647;",
        "abs x = ref -2147483648;",
        "abs x: Int = ref -(2147483648);",
        "abs x = ref 4294967297i64;",
        "abs x: i64 = ref 4294967297i64;",
        "abs x = ref if t { 4294967297i64 } else { 1i64 };",
        "abs x = ref 4294967297 as i64;",
        "wide(x: ref 4294967297i64);",
        "look(x: ref 5);",
    ] {
        assert_accepted(&observing(statement));
    }
}

/// `~` acts on a value that has its type already, so a literal under it is an `Int` or what its
/// suffix says, wherever the operator stands. A place of another type compares the types.
/// REQ-TYPE-0100, REQ-TYPE-0065
/// GitHub issue #408
#[test]
fn a_literal_under_a_bitwise_not_is_an_int() {
    for taken in [
        "erg x = #;",
        "erg x: Int = #;",
        "erg x = 1 + #;",
        "erg x = # & 255;",
        "erg x = -#;",
        "erg x = (#) as i64;",
        "erg x = if t { # } else { 1 };",
        "erg x = case t { true => #, _ => 1, };",
        "erg x = 1; x = #;",
        "abs x = ref #;",
        "look(x: ref #);",
        "take(x: #);",
        "any(x: #);",
        "println(int: #);",
        "if # == 1 { take(x: 1); }",
    ] {
        for literal in
            ["~4294967297", "~(4294967297)", "~~2147483648", "~-2147483649", "~0xFFFFFFFF"]
        {
            assert_rejected(&observing(&taken.replace('#', literal)), OUT_OF_RANGE);
        }
        for literal in ["~2147483647", "~-2147483648", "~(-(2147483648))", "~~5"] {
            assert_accepted(&observing(&taken.replace('#', literal)));
        }
    }
    for (statement, code) in [
        ("erg x: i64 = ~4294967297;", "E1027"),
        ("erg x: u8 = ~4294967297;", "E1027"),
        ("wide(x: ~4294967297);", "E1025"),
        ("erg x = ~300u8;", OUT_OF_RANGE),
    ] {
        assert_rejected(&observing(statement), code);
    }
    assert_rejected("const K: Int = ~4294967297; verb main() { }", OUT_OF_RANGE);
    for statement in
        ["erg x = ~4294967297i64;", "erg x: i64 = ~4294967297i64;", "wide(x: ref ~4294967297i64);"]
    {
        assert_accepted(&observing(statement));
    }
}

/// The count says nothing about the type of the value that is shifted, so a literal on the left is
/// an `Int` or what its suffix says, wherever the shift stands. A place of another type compares
/// the types.
/// REQ-TYPE-0103, REQ-TYPE-0065
/// GitHub issue #417
#[test]
fn a_literal_that_is_shifted_is_an_int() {
    for taken in [
        "erg x = #;",
        "erg x: Int = #;",
        "erg x = 1 + (#);",
        "erg x = (#) as i64;",
        "erg x = if t { # } else { 1 };",
        "erg x = 1; x = #;",
        "look(x: ref #);",
        "take(x: #);",
        "any(x: #);",
        "println(int: #);",
        "if (#) == 1 { take(x: 1); }",
    ] {
        for literal in [
            "4294967297 << 2u32",
            "(4294967297) >> 1u32",
            "2147483648 << 1u32",
            "0xFFFFFFFF >> 1u32",
        ] {
            assert_rejected(&observing(&taken.replace('#', literal)), OUT_OF_RANGE);
        }
        for literal in ["2147483647 >> 1u32", "(-(2147483648)) >> 1u32", "5 << 2u32"] {
            assert_accepted(&observing(&taken.replace('#', literal)));
        }
    }
    for (statement, code) in [
        ("erg x: i64 = 4294967297 << 2u32;", "E1027"),
        ("wide(x: 4294967297 << 2u32);", "E1025"),
        ("erg x = 300u8 << 2u32;", OUT_OF_RANGE),
        ("erg x = --2147483648 >> 1u32;", "E1138"),
    ] {
        assert_rejected(&observing(statement), code);
    }
    for statement in ["erg x = 4294967297i64 << 2u32;", "erg x: i64 = 4294967297i64 >> 2u32;"] {
        assert_accepted(&observing(statement));
    }
}

/// `-%` takes its operand as `~` does. The one literal that no `Int` holds and that it takes is
/// 2147483648, whose negation is the smallest `Int`.
/// REQ-TYPE-0102, REQ-TYPE-0065
/// GitHub issue #415
#[test]
fn a_literal_under_a_wrapping_negation_is_an_int() {
    for taken in [
        "erg x = #;",
        "erg x: Int = #;",
        "erg x = 1 +% #;",
        "erg x = -#;",
        "erg x = (#) as i64;",
        "erg x = if t { # } else { 1 };",
        "erg x = case t { true => #, _ => 1, };",
        "erg x = 1; x = #;",
        "abs x = ref #;",
        "take(x: #);",
        "any(x: #);",
        "println(int: #);",
        "if # == 1 { take(x: 1); }",
    ] {
        for literal in [
            "-%4294967297",
            "-%(4294967297)",
            "-%-2147483649",
            "-%2147483649",
            "-%-%2147483649",
            "~-%4294967297",
            "-%0x80000001",
        ] {
            assert_rejected(&observing(&taken.replace('#', literal)), OUT_OF_RANGE);
        }
        for literal in
            ["-%2147483648", "-%(2147483648)", "-%0x80000000", "-%-2147483648", "-%5", "-%~5"]
        {
            assert_accepted(&observing(&taken.replace('#', literal)));
        }
    }
    for (statement, code) in [
        ("erg x: i64 = -%4294967297;", "E1027"),
        ("wide(x: -%4294967297);", "E1025"),
        ("erg x = -%300u8;", OUT_OF_RANGE),
        ("erg x = -%(-(-2147483648));", "E1138"),
        ("erg x = ~(-(-2147483648));", "E1138"),
    ] {
        assert_rejected(&observing(statement), code);
    }
    assert_rejected("const K: Int = -%4294967297; verb main() { }", OUT_OF_RANGE);
    assert_accepted("const K: Int = -%2147483648; verb main() { }");
    for statement in ["erg x = -%4294967297i64;", "erg x: i64 = -%4294967297i64;"] {
        assert_accepted(&observing(statement));
    }
}

fn observing(statement: &str) -> String {
    format!(
        "verb look(abs x: Int) {{ }} verb wide(abs x: i64) {{ }} verb any[T](abs x: T) {{ }} \
         verb take(erg x: Int) {{ }} \
         verb run(erg t: Bool) {{ {statement} }} verb main() {{ run(t: true); }}"
    )
}
