//! The parser records `target.name(arguments)` as a dotted call, the spelling as
//! written, before names are resolved (ADR-0136).

use actus::ast::{Expr, Stmt, TopLevelDecl};
use actus::lexer::scan;
use actus::parser::parse;

/// The expression that the verb `main` of `source` returns.
fn returned_expression(source: &str) -> Expr {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    let Some(TopLevelDecl::Verb(verb)) = program.declarations.last() else {
        panic!("expected the last declaration to be a verb")
    };
    match verb.body.statements.last() {
        Some(Stmt::Return { value: Some(value), .. }) => value.clone(),
        other => panic!("expected a returned value, found {other:?}"),
    }
}

/// REQ-PARSE-0004
#[test]
fn a_call_on_a_value_is_a_dotted_call() {
    let value = returned_expression("verb main(abs x: Counter) -> Int { return x.f(1); }");
    let Expr::DottedCall { target, name, arguments, .. } = value else {
        panic!("expected a dotted call, found {value:?}")
    };
    assert_eq!(name, "f");
    assert_eq!(arguments.len(), 1);
    assert!(matches!(*target, Expr::Identifier { ref name, .. } if name == "x"));
}

/// REQ-PARSE-0004
#[test]
fn a_variant_with_a_payload_is_a_dotted_call_before_resolution() {
    let value = returned_expression("verb main() -> Shape { return Shape.Circle(2); }");
    let Expr::DottedCall { target, name, arguments, .. } = value else {
        panic!("expected a dotted call, found {value:?}")
    };
    assert_eq!(name, "Circle");
    assert_eq!(arguments.len(), 1);
    assert!(matches!(*target, Expr::Identifier { ref name, .. } if name == "Shape"));
}

/// REQ-PARSE-0004
#[test]
fn a_generic_variant_with_a_payload_is_a_dotted_call_on_the_generic_spelling() {
    let value = returned_expression("verb main() -> Option[Int] { return Option[Int].Some(1); }");
    let Expr::DottedCall { target, name, .. } = value else {
        panic!("expected a dotted call, found {value:?}")
    };
    assert_eq!(name, "Some");
    assert!(
        matches!(*target, Expr::Identifier { ref name, .. } if name == "Option[Int]"),
        "{target:?}"
    );
}

/// REQ-PARSE-0004
#[test]
fn a_member_without_arguments_is_a_field_access() {
    let value = returned_expression("verb main(abs x: Counter) -> Int { return x.count; }");
    assert!(matches!(value, Expr::FieldAccess { ref field, .. } if field == "count"), "{value:?}");
}
