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

fn literal_error(body: &str) -> Option<(String, String)> {
    let source = main_with(body);
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    analyze(&program).err().map(|error| {
        let rendered = actus::diagnostics::semantic_diagnostic(&error);
        (rendered.code().to_owned(), rendered.message().to_owned())
    })
}

/// REQ-TYPE-0056, REQ-CG-0055
#[test]
fn a_literal_arm_outside_the_range_of_the_receiving_type_is_rejected() {
    for (label, body, literal, receiver) in [
        ("arm", "erg x: u8 = case c { 0 => 300, _ => 3, };", "300", "u8"),
        ("block arm", "erg x: u8 = case c { 0 => { 300; }, _ => 3, };", "300", "u8"),
        ("last arm", "erg x: u8 = case c { 0 => 3, _ => { 256; }, };", "256", "u8"),
        ("negative", "erg x: u8 = case c { 0 => -1, _ => 3, };", "-1", "u8"),
        (
            "if tail",
            "erg x: u8 = case c { 0 => { if c == 1 { 300; } else { 2; } }, _ => 3, };",
            "300",
            "u8",
        ),
        (
            "else branch",
            "erg x: u8 = case c { 0 => { if c == 1 { 2; } else { 300; } }, _ => 3, };",
            "300",
            "u8",
        ),
        (
            "else if",
            "erg x: u8 = case c { 0 => { if c == 1 { 1; } else if c == 4 { 300; } else { 2; } }, _ => 3, };",
            "300",
            "u8",
        ),
        (
            "if in if tail",
            "erg x: u8 = case c { 0 => { if c == 1 { if c == 2 { 300; } else { 5; } } else { 2; } }, _ => 3, };",
            "300",
            "u8",
        ),
        (
            "signed if tail",
            "erg x: i8 = case c { 0 => { if c == 1 { -129; } else { 2; } }, _ => 3, };",
            "-129",
            "i8",
        ),
        (
            "case in case",
            "erg x: u8 = case c { 0 => { case c { 1 => 300, _ => 4, }; }, _ => 3, };",
            "300",
            "u8",
        ),
        ("assignment", "erg x: u8 = 1; x = case c { 0 => { 300; }, _ => 3, };", "300", "u8"),
    ] {
        let expected = format!("literal `{literal}` is outside the range of `{receiver}`");
        let found = literal_error(body);
        let found = found.as_ref().map(|(code, message)| (code.as_str(), message.as_str()));
        assert_eq!(found, Some(("E1068", expected.as_str())), "{label}: {body}");
    }
}

/// REQ-TYPE-0056, REQ-CG-0055
#[test]
fn a_literal_arm_inside_the_range_of_the_receiving_type_is_accepted() {
    for (label, body) in [
        ("block arm", "erg x: u8 = case c { 0 => { 255; }, _ => 3, };"),
        ("if tail", "erg x: u8 = case c { 0 => { if c == 1 { 255; } else { 2; } }, _ => 3, };"),
        (
            "signed if tail",
            "erg x: i8 = case c { 0 => { if c == 1 { -128; } else { 2; } }, _ => 3, };",
        ),
        ("literal that is not the tail", "erg x: u8 = case c { 0 => { 300; 7; }, _ => 3, };"),
        (
            "statement case in an arm",
            "erg x: u8 = case c { 0 => { case c { 1 => { 300; }, _ => { 4; }, }; 7; }, _ => 3, };",
        ),
        ("statement case", "case c { 0 => { 300; }, _ => { 3; }, };"),
    ] {
        assert_eq!(literal_error(body), None, "{label}: {body}");
    }
}

/// The places that receive a value of the floating type `T`, with `VALUE` for the value.
const FLOAT_PLACES: [&str; 8] = [
    "erg f: T = VALUE; return 0;",
    "erg f: T = 0.5T; f = VALUE; return 0;",
    "return take(v: VALUE);",
    "erg f: T = give(k: k, w: w); return 0;",
    "erg h = Held { v: VALUE, }; return 0;",
    "erg h = Held { v: 0.5T, }; h.v = VALUE; return 0;",
    "erg o = Option[T].Some(VALUE); drop(o); return 0;",
    "erg a = Array[T, 2](); a[0] = VALUE; return 0;",
];

/// Every form of a conditional whose arms hand over `A` and `B`.
const FLOAT_CHOICES: [&str; 5] = [
    "if k == 0 { A } else { B }",
    "case k { 0 => A, _ => B, }",
    "case k { 0 => { A; }, _ => { B; }, }",
    "case k { 0 => { if k == 1 { A; } else { B; } }, _ => A, }",
    "case k { 0 => if k == 1 { A } else { B }, _ => { case k { 1 => A, _ => B, }; }, }",
];

/// The code for `choice` of `first` and `second` at `place`, all of the floating type `ty`.
fn float_code(
    ty: &str,
    place: &str,
    choice: &str,
    (first, second): (&str, &str),
) -> Option<String> {
    let value = choice.replace('A', first).replace('B', second);
    let statements = place.replace("VALUE", &value).replace('T', ty);
    let source = format!(
        "struct Held {{ v: {ty}, }} verb take(erg v: {ty}) -> Int {{ return 0; }} \
verb give(erg k: Int, erg w: {ty}) -> {ty} {{ return {value}; }} \
verb run(erg k: Int, erg w: {ty}) -> Int {{ {statements} }} \
verb main() -> Int {{ return run(k: 0, w: 1.5{ty}); }}"
    );
    error_code(&source)
}

/// REQ-TYPE-0064
#[test]
fn a_float_literal_of_an_arm_takes_the_type_of_the_place() {
    for ty in ["f32", "f64"] {
        for place in FLOAT_PLACES {
            for choice in FLOAT_CHOICES {
                for arms in [("1.5", "2.5"), ("1.5", "w"), ("w", "2.5")] {
                    let code = float_code(ty, place, choice, arms);
                    assert_eq!(code, None, "{ty}: {place}: {choice}: {arms:?}");
                }
            }
        }
    }
}

/// The places that receive a value of the integer type `T`, with `VALUE` for the value.
const INTEGER_PLACES: [&str; 9] = [
    "erg f: T = VALUE; return 0;",
    "erg f: T = w; f = VALUE; return 0;",
    "erg f: T = w; f += VALUE; return 0;",
    "return take(v: VALUE);",
    "erg f: T = give(k: k); return 0;",
    "erg h = Held { v: VALUE, }; return 0;",
    "erg h = Held { v: w, }; h.v = VALUE; return 0;",
    "erg o = Option[T].Some(VALUE); drop(o); return 0;",
    "erg a = Array[T, 2](); a[0] = VALUE; return 0;",
];

/// Every form of a conditional whose arms hand over `A` and `B`, with an arm that acts first.
const INTEGER_CHOICES: [&str; 8] = [
    "if k == 0 { A } else { B }",
    "if k == 0 { println(int: k); A } else if k == 1 { B } else { A }",
    "if k == 0 { if k == 1 { A } else { B } } else { A }",
    "case k { 0 => A, _ => B, }",
    "case k { 0 => { A; }, _ => { println(int: k); B; }, }",
    "case k { 0 => { if k == 1 { A; } else { B; } }, _ => A, }",
    "case k { 0 => if k == 1 { A } else { B }, _ => { case k { 1 => { A; }, _ => B, }; }, }",
    "case k { 0 => { return 7; }, _ => { A; }, }",
];

/// The code and the message for `choice` of `first` and 1 at `place`, which is of the type `ty`.
fn integer_error(ty: &str, place: &str, choice: &str, first: &str) -> Option<(String, String)> {
    let value = choice.replace('A', first).replace('B', "1");
    let given = if place.contains("give") { &value } else { "1" };
    let statements = place.replace("VALUE", &value).replace(": T", &format!(": {ty}"));
    let statements = statements.replace("[T", &format!("[{ty}"));
    let source = format!(
        "struct Held {{ v: {ty}, }} verb take(erg v: {ty}) -> Int {{ return 0; }} \
verb give(erg k: Int) -> {ty} {{ return {given}; }} \
verb run(erg k: Int, erg w: {ty}) -> Int {{ {statements} }} \
verb main() -> Int {{ return run(k: 0, w: 1); }}"
    );
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "{source}: {errors:?}");
    let program = parse(tokens).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    analyze(&program).err().map(|error| {
        let rendered = actus::diagnostics::semantic_diagnostic(&error);
        (rendered.code().to_owned(), rendered.message().to_owned())
    })
}

/// A literal that no `Int` holds takes the type of the place in every form of an arm, and one that
/// the place cannot hold is reported against the type of the place.
///
/// REQ-TYPE-0056
#[test]
fn an_integer_literal_that_ends_an_arm_is_judged_by_the_type_of_the_place() {
    for (ty, held, outside) in [
        ("u32", "4294967295", "4294967296"),
        ("u64", "18446744073709551615", "18446744073709551616"),
        ("i64", "-9223372036854775808", "9223372036854775808"),
        ("Usize", "4294967296", "-1"),
    ] {
        for place in INTEGER_PLACES {
            for choice in INTEGER_CHOICES {
                let found = integer_error(ty, place, choice, held);
                assert_eq!(found, None, "{ty}: {place}: {choice}");
                let message = format!("literal `{outside}` is outside the range of `{ty}`");
                let found = integer_error(ty, place, choice, outside);
                let expected = Some(("E1068".to_owned(), message));
                assert_eq!(found, expected, "{ty}: {place}: {choice}");
            }
        }
    }
}

/// A literal that no place receives is an `Int`: one that ends an arm of an inferred owner or of a
/// statement, and one that stands before the value of its arm.
///
/// REQ-TYPE-0056, REQ-CG-0055
#[test]
fn a_literal_that_no_place_receives_is_an_int() {
    for body in [
        "erg n = if c == 0 { 4294967295 } else { 1 };",
        "erg n = case c { 0 => { 4294967295; }, _ => 1, };",
        "case c { 0 => { 4294967295; }, _ => { 1; }, };",
        "if c == 0 { 4294967295; } else { 1; }",
        "erg n: u32 = if c == 0 { 4294967295; 2 } else { 1 };",
        "erg n: u32 = case c { 0 => { 4294967295; 2; }, _ => 1, };",
    ] {
        let message = "literal `4294967295` is outside the range of `Int`".to_owned();
        assert_eq!(literal_error(body), Some(("E1068".to_owned(), message)), "{body}");
    }
}

/// A suffixed literal keeps its own type, and so does a value of another floating type.
///
/// REQ-TYPE-0064
#[test]
fn a_float_literal_of_another_type_is_no_value_of_the_arm() {
    for (ty, other) in [("f32", "1.5f64"), ("f64", "1.5f32")] {
        for choice in FLOAT_CHOICES {
            for arms in [("2.5", other), (other, "w")] {
                let place = "erg f: T = VALUE; return 0;";
                let code = float_code(ty, place, choice, arms);
                assert_eq!(code.as_deref(), Some("E1025"), "{ty}: {choice}: {arms:?}");
            }
        }
    }
}

/// The program that the analysis returns says the type that a place gave a literal.
///
/// REQ-CG-0058
#[test]
fn the_judged_program_holds_the_type_of_every_float_literal() {
    let source = "verb take(erg v: f32) -> f32 { return 1.25; } \
verb main() -> Int { erg a: f32 = 2.5; a = 3.5; a = take(v: 4.5); \
a = if a < a { 5.5 } else { 6.5 }; erg w: f64 = 7.5; erg free = 8.5; return 0; }";
    let (tokens, _) = scan(source);
    let program = parse(tokens).expect("the source parses");
    let analysis = actus::semantic::analyze_program(&program).expect("the source is accepted");
    let held = format!("{:?}", analysis.program());
    let suffix_of = |value: &str| {
        let literal = format!("FloatLiteral {{ value: \"{value}\", suffix: ");
        let start = held.find(&literal).unwrap_or_else(|| panic!("no literal {value}"));
        held[start + literal.len()..].starts_with("Some(\"f32\")")
    };
    for value in ["1.25", "2.5", "3.5", "4.5", "5.5", "6.5"] {
        assert!(suffix_of(value), "{value} is an f32");
    }
    for value in ["7.5", "8.5"] {
        assert!(!suffix_of(value), "{value} is an f64");
    }
}
