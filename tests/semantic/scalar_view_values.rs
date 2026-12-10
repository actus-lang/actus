//! A view or a loan of a scalar is a value (ADR-0126, bug #268): reading it
//! copies the word, so it may be returned, bound to an owner and handed to a
//! `dat` parameter. A view or loan of a participant stays rejected.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticError, SemanticErrorKind, analyze};

fn analyze_source(source: &str) -> Result<(), SemanticError> {
    let source = format!("verb take(dat v: Int) -> Int {{ return v; }} {source}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse")).map(|_| ())
}

/// REQ-COPY-0031, BUG-0268
#[test]
fn a_scalar_view_is_returned_bound_and_handed_over() {
    for source in [
        "verb n(abs value: Int) -> Int { return value; }",
        "verb n(abs value: u8) -> u8 { return (value); }",
        "verb n(abs value: Int) -> Int { erg own = value; return own; }",
        "verb n(abs value: Int) -> Int { return take(v: value); }",
        "verb n() -> Int { erg x = 5; abs y = ref x; return y; }",
    ] {
        if let Err(error) = analyze_source(source) {
            panic!("`{source}` must be accepted, found {:?}", error.kind);
        }
    }
}

/// REQ-COPY-0031, BUG-0268
#[test]
fn a_scalar_loan_is_returned_bound_and_handed_over() {
    for source in [
        "verb n(ins value: Int) -> Int { return value; }",
        "verb n(ins value: Int) -> Int { value += 1; erg own = value; return own; }",
        "verb n(ins value: Int) -> Int { return take(v: value); }",
    ] {
        if let Err(error) = analyze_source(source) {
            panic!("`{source}` must be accepted, found {:?}", error.kind);
        }
    }
}

/// Whether an error kind is the one a case expects.
type ExpectedKind = fn(&SemanticErrorKind) -> bool;

/// REQ-COPY-0031, REQ-OWN-0037
#[test]
fn a_view_or_loan_of_a_participant_stays_rejected() {
    let cases: [(&str, ExpectedKind); 5] = [
        ("struct P { x: Int, } verb n(abs p: P) -> P { return p; }", |kind| {
            matches!(kind, SemanticErrorKind::BorrowedReturn { .. })
        }),
        ("verb n[T](abs item: T) -> T { return item; }", |kind| {
            matches!(kind, SemanticErrorKind::BorrowedReturn { .. })
        }),
        ("verb n(abs b: Buffer) { erg own = b; }", |kind| {
            matches!(kind, SemanticErrorKind::InvalidOwnerInitializer { .. })
        }),
        ("verb n(ins b: Buffer) -> Buffer { return b; }", |kind| {
            matches!(kind, SemanticErrorKind::EscapingLoan { .. })
        }),
        ("verb eat(dat b: Buffer) { drop(b); } verb n(abs b: Buffer) { eat(b: dat b); }", |kind| {
            matches!(kind, SemanticErrorKind::InvalidDatArgument { .. })
        }),
    ];
    for (source, expected) in cases {
        let error = analyze_source(source).expect_err(source);
        assert!(expected(&error.kind), "`{source}`: {:?}", error.kind);
    }
}
