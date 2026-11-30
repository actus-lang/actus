//! Bugs #42 and #43: pattern diagnostics name the real enum, variant and
//! type instead of placeholders, and an unknown variant is reported as one.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// The code and message of the one error `source` produces.
fn semantic_error(source: &str) -> (String, String) {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    let error = analyze(&program).expect_err("source must be rejected");
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    (diagnostic.code().to_owned(), diagnostic.message().to_owned())
}

const SHAPE: &str =
    "enum Shape { Circle(Int), Dot, } enum Named { Circle { radius: Int, }, Dot, } ";

fn shape_case(arms: &str) -> String {
    format!("{SHAPE}verb f(erg s: Shape) -> Int {{ return case s {{ {arms} }}; }}")
}

#[test]
fn a_wrong_positional_count_in_a_pattern_names_the_variant() {
    let source = shape_case("Shape.Circle(a, b) => a, Shape.Dot => 2,");
    let (code, message) = semantic_error(&source);
    assert_eq!(code, "E1041");
    assert_eq!(message, "wrong argument count for `Shape.Circle`: expected 1, found 2");
}

#[test]
fn an_unknown_field_in_a_pattern_names_the_variant() {
    let source = format!(
        "{SHAPE}verb f(erg s: Named) -> Int {{ return case s {{ Named.Circle(size: size) => size, Named.Dot => 2, }}; }}"
    );
    let (code, message) = semantic_error(&source);
    assert_eq!(code, "E1042");
    assert_eq!(message, "unknown field `size` for variant `Named.Circle`");
}

#[test]
fn a_positional_argument_for_a_named_variant_asks_for_a_name() {
    let source = format!("{SHAPE}verb f() -> Int {{ erg n: Named = Named.Circle(1); return 0; }}");
    let (code, message) = semantic_error(&source);
    assert_eq!(code, "E1042");
    assert_eq!(
        message,
        "variant `Named.Circle` takes named fields; write each argument as `name: value`"
    );
}

#[test]
fn a_payload_shape_mismatch_shows_both_pattern_shapes() {
    let source = shape_case("Shape.Circle => 1, Shape.Dot => 2,");
    let (code, message) = semantic_error(&source);
    assert_eq!(code, "E1048");
    assert_eq!(message, "pattern type mismatch: expected `Shape.Circle(_)`, found `Shape.Circle`");
}

#[test]
fn a_case_on_a_scalar_without_a_wildcard_names_the_scalar_type() {
    let source = "verb f(erg s: Int) -> Int { return case s { 1 => 1, }; }";
    let (code, message) = semantic_error(source);
    assert_eq!(code, "E1045");
    assert_eq!(message, "non-exhaustive match on `Int`; missing: _");
}

#[test]
fn an_unknown_variant_is_reported_before_exhaustiveness() {
    for arms in [
        "Shape.Square => 1, Shape.Dot => 2,",
        "Shape.Square => 1,",
        "Shape.Circle(a) => a, Shape.Square => 3,",
    ] {
        let (code, message) = semantic_error(&shape_case(arms));
        assert_eq!(code, "E1040", "{arms}");
        assert_eq!(message, "unknown variant `Square` for enum `Shape`", "{arms}");
    }
}

#[test]
fn a_missing_variant_is_still_non_exhaustive() {
    let (code, message) = semantic_error(&shape_case("Shape.Dot => 2,"));
    assert_eq!(code, "E1045");
    assert_eq!(message, "non-exhaustive match on `Shape`; missing: Circle");
}

#[test]
fn a_receiver_type_mismatch_closes_every_quoted_name() {
    let source = "struct Counter { n: Int, } struct Other { n: Int, } verb double(abs self: Counter) -> Int { return 2; } verb main() { erg o: Other = Other { n: 1, }; abs view = ref o; println(int: double(self: abs view)); }";
    let (code, message) = semantic_error(source);
    assert_eq!(code, "E1025");
    assert_eq!(message, "type mismatch for `self` in `double`: expected `Counter`, found `Other`");
}
