//! A dotted call that is not a constructor is reported with `E1152` before the analysis starts
//! (ADR-0136), wherever it stands: the analysis never receives one.

use actus::ast::Role;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{DottedCallRewrite, SemanticError, SemanticErrorKind, analyze};

fn error_of(source: &str) -> SemanticError {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse")).expect_err("the program is rejected")
}

fn rewrite_of(error: SemanticError) -> DottedCallRewrite {
    match error.kind {
        SemanticErrorKind::DottedCallForm { rewrite: Some(rewrite), .. } => rewrite,
        other => panic!("expected E1152 with a rewrite, found {other:?}"),
    }
}

const SHAPES: &str = "enum Shape { Circle(Int), Dot, } struct C { n: Int, } \
verb bump(ins self: C) -> Int { self.n = self.n + 1; return self.n; } ";

/// REQ-DIAG-0013, REQ-TYPE-0016
#[test]
fn a_method_spelling_in_a_guard_is_e1152_with_its_fix() {
    let source = format!(
        "{SHAPES}verb area(abs s: Shape, ins c: C) -> Int {{ return case s {{ \
         Shape.Circle(r) if c.bump() > 0 => 1, Shape.Circle(r) => 2, Shape.Dot => 3, }}; }} \
         verb main() {{}}"
    );
    let error = error_of(&source);
    assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1152");
    assert_eq!(&source[error.span.start..error.span.end], "c.bump()");
    let rewrite = rewrite_of(error);
    assert_eq!(rewrite.role, Some(Role::Ins));
    assert!(rewrite.safe);
}

/// REQ-DIAG-0013, REQ-TYPE-0016
#[test]
fn a_method_spelling_in_a_constant_is_e1152() {
    let source = format!("{SHAPES}const LIMIT: Int = make().bump(); verb main() {{}}");
    let error = error_of(&source);
    assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1152");
}

/// REQ-DIAG-0013, REQ-TYPE-0016
#[test]
fn a_method_spelling_in_a_typed_position_is_e1152() {
    let source = format!(
        "{SHAPES}verb main() -> Int {{ erg c = C {{ n: 1, }}; erg total: Int = c.bump() + 1; return total; }}"
    );
    let error = error_of(&source);
    assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1152");
    assert_eq!(&source[error.span.start..error.span.end], "c.bump()");
}

/// REQ-DIAG-0013, REQ-TYPE-0016
#[test]
fn a_method_spelling_in_an_origin_position_is_e1152() {
    let source = "struct B { n: Int, } verb head(abs input: Buffer) -> abs Buffer { return input.raw_slice(0, 1); } verb main() {}";
    let error = error_of(source);
    assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1152");
}

/// REQ-DIAG-0013
#[test]
fn the_fix_of_a_loop_bound_receiver_needs_review() {
    let source = format!(
        "{SHAPES}verb main() -> Int {{ erg total = 0; for erg n in 0..2 {{ total = total + n.bump(); }} return total; }}"
    );
    let error = error_of(&source);
    assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1152");
    assert!(!rewrite_of(error).safe, "the role of a loop binding is not a declared fact");
}

/// REQ-DIAG-0013
#[test]
fn a_name_that_declares_different_roles_for_self_has_no_fix() {
    let source = "struct C { n: Int, } struct D { n: Int, } \
        verb take(ins self: C) -> Int { return 1; } verb take(dat self: D) -> Int { return 2; } \
        verb main() -> Int { erg c = C { n: 1, }; return c.take(); }";
    let error = error_of(source);
    assert!(matches!(error.kind, SemanticErrorKind::DottedCallForm { rewrite: None, .. }));
}

/// REQ-DIAG-0013
#[test]
fn two_verbs_of_one_name_with_the_same_role_need_review() {
    let source = "struct C { n: Int, } struct D { n: Int, } \
        verb take(ins self: C) -> Int { return 1; } verb take(ins self: D) -> Int { return 2; } \
        verb main() -> Int { erg c = C { n: 1, }; return c.take(); }";
    let rewrite = rewrite_of(error_of(source));
    assert_eq!(rewrite.role, Some(Role::Ins));
    assert!(!rewrite.safe);
}
