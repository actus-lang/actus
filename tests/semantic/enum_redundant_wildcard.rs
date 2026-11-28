//! Bug #137: a `_` after unguarded arms that name every variant of the enum
//! can never match and is `E1046`, at the `_`. A `_` that covers an unnamed
//! variant is accepted, and a guarded arm does not name its variant.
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

fn light_case(arms: &str) -> String {
    format!(
        "enum Light {{ Red, Green, Blue, }} \
verb f(abs l: Light) -> Int {{ return case l {{ {arms} }}; }} \
verb main() -> Int {{ erg l: Light = Light.Red; return f(l: abs l); }}"
    )
}

#[test]
fn a_wildcard_covering_an_unnamed_variant_is_accepted() {
    assert_eq!(analyze_source(&light_case("Light.Red => 1, Light.Green => 2, _ => 3,")), None);
}

#[test]
fn every_variant_named_without_a_wildcard_is_accepted() {
    let arms = "Light.Red => 1, Light.Green => 2, Light.Blue => 3,";
    assert_eq!(analyze_source(&light_case(arms)), None);
}

#[test]
fn a_wildcard_after_every_variant_is_unreachable_at_the_wildcard() {
    let source = light_case("Light.Red => 1, Light.Green => 2, Light.Blue => 3, _ => 4,");
    let (code, message, text) = analyze_source(&source).expect("rejected");
    assert_eq!((code.as_str(), message.as_str()), ("E1046", "unreachable pattern `_`"));
    assert_eq!(text, "_");
}

#[test]
fn a_guarded_arm_does_not_name_its_variant() {
    let arms = "Light.Red => 1, Light.Green => 2, Light.Blue if 1 > 0 => 3, _ => 4,";
    assert_eq!(analyze_source(&light_case(arms)), None);
}
