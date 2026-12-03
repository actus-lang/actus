//! A dotted call or a field access whose target names an enum type is a
//! constructor (ADR-0136). The diagnostics of a wrong constructor keep the
//! kind and the span that the spelling `Type.Variant(..)` and `Type.Variant`
//! always had: the whole constructor, or the payload argument that is wrong.
use actus::lexer::{SourceSpan, scan};
use actus::parser::parse;
use actus::semantic::{SemanticError, SemanticErrorKind, analyze};

const PRELUDE: &str = "enum Shape { Circle(Int), Dot, } ";

fn analyze_main(body: &str) -> (String, Result<actus::semantic::SemanticModel, SemanticError>) {
    let source = format!("{PRELUDE}verb main() {{ {body} }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let result = analyze(&parse(tokens).expect("source should parse"));
    (source, result)
}

/// The span of the first `text` in `source`.
fn span_of(source: &str, text: &str) -> SourceSpan {
    let start = source.find(text).expect("the text is in the source");
    SourceSpan::new(start, start + text.len())
}

fn rejected(body: &str, text: &str) -> (SemanticErrorKind, SourceSpan) {
    let (source, result) = analyze_main(body);
    let error = result.expect_err("the constructor is wrong");
    assert_eq!(error.span, span_of(&source, text), "{error:?}");
    (error.kind, error.span)
}

/// REQ-TYPE-0015
#[test]
fn an_unknown_variant_of_a_call_is_reported_on_the_whole_constructor() {
    let (kind, _) = rejected("erg s = Shape.Square(1);", "Shape.Square(1)");
    assert!(matches!(
        kind,
        SemanticErrorKind::UnknownEnumVariant { enum_name, variant }
            if enum_name == "Shape" && variant == "Square"
    ));
}

/// REQ-TYPE-0015
#[test]
fn an_unknown_variant_without_a_payload_is_reported_on_the_whole_constructor() {
    let (kind, _) = rejected("erg s = Shape.Square;", "Shape.Square");
    assert!(matches!(
        kind,
        SemanticErrorKind::UnknownEnumVariant { variant, .. } if variant == "Square"
    ));
}

/// REQ-TYPE-0015
#[test]
fn a_payload_of_the_wrong_length_is_reported_on_the_whole_constructor() {
    let (kind, _) = rejected("erg s = Shape.Circle(1, 2);", "Shape.Circle(1, 2)");
    assert!(matches!(
        kind,
        SemanticErrorKind::EnumVariantArgumentCount { expected: 1, found: 2, .. }
    ));
}

/// REQ-TYPE-0015
#[test]
fn a_variant_with_a_payload_written_without_one_is_reported_on_the_constructor() {
    let (kind, _) = rejected("erg s = Shape.Circle;", "Shape.Circle");
    assert!(matches!(
        kind,
        SemanticErrorKind::EnumVariantArgumentCount { expected: 1, found: 0, .. }
    ));
}

/// REQ-TYPE-0015
#[test]
fn a_payload_of_the_wrong_type_is_reported_on_the_argument() {
    let (kind, _) = rejected("erg s = Shape.Circle(true);", "true");
    assert!(matches!(
        kind,
        SemanticErrorKind::EnumVariantArgumentTypeMismatch { expected, found, .. }
            if expected == "Int" && found == "Bool"
    ));
}

/// REQ-TYPE-0015
#[test]
fn a_generic_constructor_checks_its_payload_against_the_type_arguments() {
    let (kind, _) = rejected("erg s = Option[Int].Some(true);", "true");
    assert!(matches!(
        kind,
        SemanticErrorKind::EnumVariantArgumentTypeMismatch { expected, found, .. }
            if expected == "Int" && found == "Bool"
    ));
}

/// REQ-TYPE-0015
#[test]
fn a_dotted_call_on_a_value_is_not_a_constructor() {
    let (_, result) = analyze_main("erg s = Shape.Dot; s.flip();");
    let error = result.expect_err("a dotted call on a value is the method spelling");
    assert!(matches!(error.kind, SemanticErrorKind::DottedCallForm { .. }), "{error:?}");
}

/// REQ-TYPE-0015
#[test]
fn constructors_of_a_declared_and_a_generic_enum_are_accepted() {
    let (_, result) = analyze_main(
        "erg a = Shape.Circle(1); erg b = Shape.Dot; erg c = Option[Shape].Some(Shape.Dot); \
         erg d = Result[Int, Int].Ok(1); erg e = Option[Int].None; drop(c); drop(d); drop(e);",
    );
    result.expect("every constructor names a variant of its enum");
}

fn arity_error(declarations: &str, body: &str) -> SemanticErrorKind {
    let source = format!("{declarations}verb main() {{ {body} }}");
    let (tokens, _) = scan(&source);
    analyze(&parse(tokens).expect("source should parse")).expect_err("wrong arity").kind
}

/// BUG-0167, REQ-TYPE-0015
#[test]
fn a_unit_variant_of_a_generic_enum_with_the_wrong_type_arguments_is_rejected() {
    let user = "enum Outcome[T] { Done(T), Fail, } ";
    for (declarations, body) in [
        ("", "erg o = Option[Int, Bool].None;"),
        ("", "erg o = Option[Int, Bool].None();"),
        (user, "erg o = Outcome[Int, Bool].Fail;"),
        (user, "erg o = Outcome[Int, Bool].Fail();"),
        (user, "erg o = Outcome.Fail;"),
        (user, "erg o = Outcome.Fail();"),
    ] {
        let kind = arity_error(declarations, body);
        assert!(
            matches!(kind, SemanticErrorKind::GenericArityMismatch { .. }),
            "{body}: expected a type-argument count error, got {kind:?}"
        );
    }
}

/// BUG-0167, REQ-TYPE-0015
#[test]
fn a_unit_variant_of_a_generic_enum_with_the_right_type_arguments_is_accepted() {
    let user = "enum Outcome[T] { Done(T), Fail, } ";
    for (declarations, body) in [
        ("", "erg o = Option[Int].None; drop(o);"),
        ("", "erg o = Option[Int].None(); drop(o);"),
        (user, "erg o = Outcome[Int].Fail;"),
        (user, "erg o = Outcome[Int].Fail();"),
    ] {
        let source = format!("{declarations}verb main() {{ {body} }}");
        let (tokens, _) = scan(&source);
        analyze(&parse(tokens).expect("source should parse"))
            .unwrap_or_else(|e| panic!("{body}: {e:?}"));
    }
}
