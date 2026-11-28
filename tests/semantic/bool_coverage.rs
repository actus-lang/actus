//! Bug #136: a `case` on `Bool` is exhaustive when unguarded `true` and
//! `false` arms are both present, so it needs no `_`. A `_` after both is
//! unreachable (`E1046`, at the `_`), and a missing value is named in
//! `E1045`. Numeric subjects still require `_`, and guarded arms never count.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// The code, message and source text of the error `source` produces, or
/// `None` if it is accepted.
fn analyze_source(source: &str) -> Option<(String, String, String)> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).err().map(|error| {
        let rendered = actus::diagnostics::semantic_diagnostic(&error);
        (
            rendered.code().to_owned(),
            rendered.message().to_owned(),
            source[error.span.start..error.span.end].to_owned(),
        )
    })
}

fn bool_case(arms: &str) -> String {
    format!(
        "verb f(abs c: Bool) -> Int {{ return case c {{ {arms} }}; }} \
verb main() -> Int {{ erg c: Bool = true; return f(c: abs c); }}"
    )
}

#[test]
fn true_and_false_cover_bool_without_a_wildcard() {
    assert_eq!(analyze_source(&bool_case("true => 1, false => 2,")), None);
    assert_eq!(analyze_source(&bool_case("false => 2, true => 1,")), None);
}

#[test]
fn a_wildcard_may_cover_the_rest_of_bool() {
    assert_eq!(analyze_source(&bool_case("true => 1, _ => 2,")), None);
    assert_eq!(analyze_source(&bool_case("_ => 2,")), None);
}

#[test]
fn true_alone_misses_false() {
    let (code, message, _) = analyze_source(&bool_case("true => 1,")).expect("rejected");
    assert_eq!(code, "E1045");
    assert_eq!(message, "non-exhaustive match on `Bool`; missing: false");
}

#[test]
fn false_alone_misses_true() {
    let (code, message, _) = analyze_source(&bool_case("false => 1,")).expect("rejected");
    assert_eq!(code, "E1045");
    assert_eq!(message, "non-exhaustive match on `Bool`; missing: true");
}

#[test]
fn a_wildcard_after_true_and_false_is_unreachable_at_the_wildcard() {
    let source = bool_case("true => 1, false => 2, _ => 3,");
    let (code, message, text) = analyze_source(&source).expect("rejected");
    assert_eq!((code.as_str(), message.as_str()), ("E1046", "unreachable pattern `_`"));
    assert_eq!(text, "_");
}

#[test]
fn a_guarded_true_does_not_cover_true() {
    let source = bool_case("true if 1 > 0 => 1, false => 2,");
    let (code, message, _) = analyze_source(&source).expect("rejected");
    assert_eq!(code, "E1045");
    assert_eq!(message, "non-exhaustive match on `Bool`; missing: true");
}

#[test]
fn a_wildcard_is_reachable_when_a_bool_arm_is_guarded() {
    assert_eq!(analyze_source(&bool_case("true if 1 > 0 => 1, false => 2, _ => 3,")), None);
}

#[test]
fn an_integer_still_requires_a_wildcard() {
    let source = "verb f(abs n: Int) -> Int { return case n { 1 => 1, 2 => 2, }; } \
verb main() -> Int { erg n: Int = 1; return f(n: abs n); }";
    let (code, message, _) = analyze_source(source).expect("rejected");
    assert_eq!(code, "E1045");
    assert_eq!(message, "non-exhaustive match on `Int`; missing: _");
}
