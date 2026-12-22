//! An element of an array before the block of an `if`, a `for` or a `case`
//! (ADR-0052).

use actus::ast::{Expr, Stmt, TopLevelDecl};
use actus::lexer::scan;
use actus::parser::parse;

/// The first statement of a verb body.
fn first_statement(body: &str) -> Stmt {
    let source = format!("verb run() -> Int {{ {body} }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "{body}: {errors:?}");
    let program = parse(tokens).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    let TopLevelDecl::Verb(verb) = &program.declarations[0] else { panic!("expected verb") };
    verb.body.statements[0].clone()
}

/// BUG-0279, REQ-PARSE-0005
#[test]
fn an_element_is_the_subject_of_a_case() {
    for body in [
        "case places[1] { _ => {}, };",
        "case abs places[i] { Option.Some(n) => {}, Option.None => {}, };",
        "case abs table[i][0] { _ => {}, };",
        "erg n = case abs places[1] { Option.Some(n) => n, Option.None => 0, };",
        "return case places[i + 1] { 1 => 2, _ => 3, };",
    ] {
        let subject = match first_statement(body) {
            Stmt::Expression { expression: Expr::Case { subject, .. }, .. }
            | Stmt::OwnerDecl { initializer: Expr::Case { subject, .. }, .. }
            | Stmt::Return { value: Expr::Case { subject, .. }, .. } => subject,
            other => panic!("{body}: {other:?}"),
        };
        assert!(matches!(*subject, Expr::Index { .. }), "{body}: {subject:?}");
    }
}

/// BUG-0279, REQ-PARSE-0005
#[test]
fn an_element_is_the_condition_of_an_if() {
    for body in ["if ready[1] { stop(); }", "if ready[i] {}", "if ready[i] { x = 1; }"] {
        let Stmt::If { condition, .. } = first_statement(body) else { panic!("{body}") };
        assert!(matches!(condition, Expr::Index { .. }), "{body}: {condition:?}");
    }
    for body in ["if n == count[1] { stop(); }", "if start(at: abs n) && ready[i] {}"] {
        let Stmt::If { condition, .. } = first_statement(body) else { panic!("{body}") };
        assert!(
            matches!(&condition, Expr::Binary { right, .. }
                if matches!(**right, Expr::Index { .. })),
            "{body}: {condition:?}"
        );
    }
}

/// BUG-0279, REQ-PARSE-0005
#[test]
fn an_element_is_the_bound_of_a_for() {
    for body in ["for erg n in 0..counts[2] { use_it(n: n); }", "for erg n in 0..counts[i] {}"] {
        let Stmt::ForRange { end, .. } = first_statement(body) else { panic!("{body}") };
        assert!(matches!(*end, Expr::Index { .. }), "{body}: {end:?}");
    }
    let Stmt::ForArray { collection, .. } = first_statement("for erg n in rows[1] {}") else {
        panic!("expected a loop over an array")
    };
    assert!(matches!(collection, Expr::Index { .. }), "{collection:?}");
}

/// A struct literal with type arguments stays one, also inside the brackets of
/// a header and when it has no fields.
///
/// BUG-0279, REQ-PARSE-0005
#[test]
fn type_arguments_stay_the_ones_of_a_struct_literal() {
    for body in [
        "erg held = Holder[Int] { value: 1, };",
        "erg held = holder[Int] { value: 1, };",
        "erg held = Empty[Int] {};",
        "erg held = empty[Int] {};",
    ] {
        let Stmt::OwnerDecl { initializer, .. } = first_statement(body) else { panic!("{body}") };
        assert!(matches!(initializer, Expr::StructLit { .. }), "{body}: {initializer:?}");
    }
    for body in ["if f(x: dat empty[Int] {}) { stop(); }", "if f(x: dat Holder[Int] { v: 1, }) {}"]
    {
        let Stmt::If { condition: Expr::Call { arguments, .. }, .. } = first_statement(body) else {
            panic!("{body}")
        };
        let literal = &arguments[0].expression;
        assert!(matches!(literal, Expr::StructLit { .. }), "{body}: {literal:?}");
    }
}

/// A struct literal in the subject of a `case` is one, with fields or inside
/// the brackets of the subject; an empty `{` after the subject is the block.
///
/// BUG-0279, REQ-PARSE-0005
#[test]
fn a_struct_literal_stands_in_the_subject_of_a_case() {
    for body in [
        "case weigh(page: dat Page { n: 4, }) { 4 => {}, _ => {}, };",
        "case weigh(page: dat Page { n: 4, }) {};",
        "case weigh(page: dat Empty { }) { _ => {}, };",
        "case weigh(page: dat Empty[Int] {}) { _ => {}, };",
        "case weigh(page: dat Holder[Int] { n: [1], }) { _ => {}, };",
    ] {
        let body = body.replace("n: [1]", "n: places[1]");
        let Stmt::Expression { expression: Expr::Case { subject, .. }, .. } =
            first_statement(&body)
        else {
            panic!("{body}")
        };
        let Expr::Call { arguments, .. } = *subject else { panic!("{body}: {subject:?}") };
        let literal = &arguments[0].expression;
        assert!(matches!(literal, Expr::StructLit { .. }), "{body}: {literal:?}");
    }
    for (body, literal) in [
        ("case Page { n: 4, } { _ => {}, };", true),
        ("case (Page { n: 4, }) { _ => {}, };", true),
        ("case page { _ => {}, };", false),
        ("case page {};", false),
    ] {
        let Stmt::Expression { expression: Expr::Case { subject, .. }, .. } = first_statement(body)
        else {
            panic!("{body}")
        };
        let written = match *subject {
            Expr::Grouping { expression, .. } => *expression,
            written => written,
        };
        let written = matches!(written, Expr::StructLit { .. });
        assert_eq!(written, literal, "{body}");
    }
}
