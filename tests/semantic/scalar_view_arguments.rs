//! A scalar has no view (ADR-0126), so a type argument written `abs <scalar>`
//! is rejected with `E1147`: the payload is a pointer, but a scalar `abs` is
//! passed by value. The same holds when a generic declaration holds `abs T` and
//! is instantiated with a scalar.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{ScalarViewTypeError, SemanticErrorKind, analyze};

fn analyze_source(source: &str) -> Result<(), SemanticErrorKind> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).map(|_| ()).map_err(|error| error.kind)
}

fn rejected_argument(source: &str) -> String {
    match analyze_source(source).expect_err("a scalar `abs` argument must be rejected") {
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Argument { type_name }) => type_name,
        other => panic!("expected a scalar view argument error, found {other:?}"),
    }
}

/// REQ-VIEW-0016
#[test]
fn option_of_an_abs_scalar_is_rejected() {
    let name = rejected_argument(
        "verb pick(abs number: Int) -> Option[abs Int] { return Option[abs Int].Some(number); } \
         verb main() {}",
    );
    assert_eq!(name, "Int");
}

/// REQ-VIEW-0016
#[test]
fn result_of_an_abs_fixed_width_integer_is_rejected() {
    let name = rejected_argument(
        "enum IoErrorLike { Failed, } \
         verb keep(abs byte: u8) -> Result[abs u8, IoErrorLike] { \
         return Result[abs u8, IoErrorLike].Ok(byte); } verb main() {}",
    );
    assert_eq!(name, "u8");
}

#[test]
fn a_user_generic_given_an_abs_scalar_is_rejected() {
    let name = rejected_argument(
        "struct Box[T] { item: T, } verb take(abs held: Box[abs Int]) {} verb main() {}",
    );
    assert_eq!(name, "Int");
}

/// `Void` holds nothing, so there is no participant that a view of it could observe.
///
/// REQ-VIEW-0016
#[test]
fn a_view_of_void_is_rejected() {
    let name = rejected_argument("verb take(abs held: Option[abs Void]) {} verb main() {}");
    assert_eq!(name, "Void");
}

/// REQ-VIEW-0016
#[test]
fn an_array_of_abs_scalars_is_rejected() {
    let name = rejected_argument("verb take(abs held: Array[abs Int, 2]) {} verb main() {}");
    assert_eq!(name, "Int");
}

/// REQ-VIEW-0016
#[test]
fn instantiating_a_declaration_with_abs_t_by_a_scalar_is_rejected() {
    let error = analyze_source(
        "struct Box[T] { abs item: Option[abs T], } verb take(abs held: Box[Int]) {} \
         verb main() {}",
    )
    .expect_err("`Box[Int]` holds `abs Int` after substitution");
    assert_eq!(
        error,
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Instantiation {
            declaration: "Box".to_owned(),
            parameter: "T".to_owned(),
            type_name: "Int".to_owned(),
        })
    );
}

/// REQ-VIEW-0016
#[test]
fn a_declaration_that_hands_a_scalar_on_to_a_view_is_rejected() {
    const PARTS: &str = "struct Seen[T] { abs x: T, n: Int, } struct Maybe[T] { o: Option[abs T], } \
        enum Kind[T] { One(abs T), Two { it: abs T, }, } struct Two[A, B] { abs a: A, erg b: B, } \
        struct Outer[T] { s: Seen[T], } enum Deep[T] { At(Outer[T]), None, } \
        verb see[T](abs a: T) -> Int { erg s = Seen[T] { x: a, n: 1, }; return s.n; } \
        verb some[T](abs a: T) -> Int { erg k = Kind[T].One(a); return 1; } \
        verb none[T](abs a: T) -> Int { erg o = Option[abs T].None; return case abs o { _ => 1, }; } \
        verb again[T](abs a: T) -> Int { return see(a: abs a); } \
        verb plain[T](abs a: T) -> Int { erg o = Option[T].None; return case abs o { _ => 1, }; } \
        verb number[T: Numeric](abs a: T) -> Int { return plain(a: abs a); } ";
    let instantiation = |declaration: &str, parameter: &str, type_name: &str| {
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Instantiation {
            declaration: declaration.to_owned(),
            parameter: parameter.to_owned(),
            type_name: type_name.to_owned(),
        })
    };
    let argument = |type_name: &str| {
        let type_name = type_name.to_owned();
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Argument { type_name })
    };
    for (program, expected) in [
        ("verb f(abs s: Seen[Int]) { }", instantiation("Seen", "T", "Int")),
        (
            "verb f(erg n: Int) { erg s = Seen[Int] { x: n, n: 1, }; }",
            instantiation("Seen", "T", "Int"),
        ),
        ("verb f(abs k: Kind[u8]) { }", instantiation("Kind", "T", "u8")),
        ("verb f(abs k: Two[f64, Buffer]) { }", instantiation("Two", "A", "f64")),
        ("verb f(abs k: Outer[Bool]) { }", instantiation("Outer", "T", "Bool")),
        ("struct Own { d: Deep[Int], }", instantiation("Deep", "T", "Int")),
        ("verb f(erg n: Int) -> Int { return see(a: abs n); }", instantiation("Seen", "T", "Int")),
        (
            "verb f(erg n: Int) -> Int { return see[Int](a: abs n); }",
            instantiation("Seen", "T", "Int"),
        ),
        ("verb f(erg n: Int) -> Int { return some(a: abs n); }", instantiation("Kind", "T", "Int")),
        ("verb f(erg n: Int) -> Int { return none(a: abs n); }", argument("Int")),
        (
            "verb f(erg n: Int) -> Int { return again(a: abs n); }",
            instantiation("Seen", "T", "Int"),
        ),
        (
            "verb f[U: Numeric](abs u: U) -> Int { return 1; } verb g[U: Numeric](abs s: Seen[U]) { }",
            instantiation("Seen", "T", "U"),
        ),
    ] {
        let error = analyze_source(&format!("{PARTS} {program} verb main() {{}}"));
        assert_eq!(error.expect_err(program), expected, "{program}");
    }
    for program in [
        "verb f(abs k: Two[Buffer, Int], abs s: Seen[Buffer], abs d: Deep[Array[Int, 2]]) { }",
        "verb f(erg n: Int, abs b: Buffer) -> Int { return see(a: abs b) + again(a: abs b) + plain(a: abs n); }",
        "verb f(erg n: Int) -> Int { return number(a: abs n); }",
    ] {
        analyze_source(&format!("{PARTS} {program} verb main() {{}}")).expect(program);
    }
}

/// A generic verb that returns a view of what it is given takes no scalar, from another generic
/// verb either.
///
/// REQ-VIEW-0016, REQ-VIEW-0060
#[test]
fn a_generic_verb_returns_no_view_of_a_scalar() {
    const VERBS: &str = "verb same[T](abs a: T) -> abs T { return ref a; } \
        verb through[T](abs a: T) -> Int { abs v = ref same(a: abs a); return 1; } \
        verb main() {} ";
    for (body, code) in [
        (
            "verb f(abs b: Buffer) -> Int { abs v = ref same(a: abs b); return through(a: abs b); }",
            None,
        ),
        ("verb f(erg n: Int) -> Int { abs v = ref same(a: abs n); return v; }", Some("E1066")),
        ("verb f(erg n: Int) -> Int { return through(a: abs n); }", Some("E1147")),
    ] {
        let program = parse(scan(&format!("{VERBS} {body}")).0).expect(body);
        let found = analyze(&program).err();
        let found =
            found.map(|error| actus::diagnostics::semantic_diagnostic(&error).code().to_owned());
        assert_eq!(found.as_deref(), code, "{body}");
    }
}

/// REQ-VIEW-0016
#[test]
fn an_abs_buffer_argument_stays_accepted() {
    analyze_source(
        "verb pick(abs source: Buffer) -> Option[abs Buffer] { \
         return Option[abs Buffer].Some(source); } verb main() {}",
    )
    .expect("a buffer can be viewed");
}

#[test]
fn instantiating_an_abs_t_declaration_by_an_aggregate_stays_accepted() {
    analyze_source(
        "struct Box[T] { abs item: Option[abs T], } verb take(abs held: Box[Buffer]) {} \
         verb main() {}",
    )
    .expect("a buffer can be viewed");
}

#[test]
fn a_plain_generic_instantiated_by_a_buffer_or_a_scalar_stays_accepted() {
    analyze_source(
        "struct Box[T] { item: T, } verb first(abs held: Box[Buffer]) {} \
         verb second(abs held: Box[Int]) {} verb main() {}",
    )
    .expect("a plain generic field is not a view");
}

/// Renders the first semantic error of `source` as `error[CODE] at L:C: ...`.
fn rendered_error(source: &str) -> String {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    let error = analyze(&program).expect_err("the literal is out of range");
    actus::diagnostics::render_semantic_error(source, &error)
}

#[test]
fn an_out_of_range_field_literal_points_at_the_literal() {
    let source = "struct S { a: u8, }\nverb main() -> Int { erg s = S { a: 300, }; return 0; }\n";
    let message = rendered_error(source);
    assert!(message.starts_with("error[E1068] at 2:37:"), "{message}");
}

#[test]
fn an_out_of_range_payload_literal_points_at_the_literal() {
    let source = "enum E { V(u8), }\nverb main() -> Int { erg e = E.V(300); return 0; }\n";
    let message = rendered_error(source);
    assert!(message.starts_with("error[E1068] at 2:34:"), "{message}");
}

#[test]
fn an_out_of_range_if_arm_literal_points_at_the_literal() {
    let source = "verb main() -> Int { erg c: Bool = true; erg a: u8 = if c { 300 } else { 2 }; return 0; }\n";
    let message = rendered_error(source);
    assert!(message.starts_with("error[E1068] at 1:61:"), "{message}");
}
