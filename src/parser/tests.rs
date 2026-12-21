//! Unit tests of the parser module: the missing-token fix, and the identities of the nodes.

use crate::lexer::{SourceSpan, scan};

use super::ParseError;
use super::fix_suggestions::*;

fn failure(source: &str) -> ParseError {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty());
    crate::parser::parse(tokens).expect_err("the source does not parse")
}

#[test]
fn inserts_after_the_previous_token_not_before_the_unexpected_one() {
    let source = "verb main() {\n    erg limit: Int = 10   # ten\n    erg other: Int = 20;\n}\n";
    let fix = missing_token_fix(&failure(source), source, 0).expect("a fix");
    assert_eq!(fix.token, ";");
    assert_eq!(&source[..fix.insertion_point], "verb main() {\n    erg limit: Int = 10");
}

#[test]
fn offers_nothing_when_several_tokens_could_follow() {
    let source = "verb main() {\n    erg limit: Int = ;\n}\n";
    assert_eq!(missing_token_fix(&failure(source), source, 0), None);
}

#[test]
fn adds_the_base_to_the_insertion_point() {
    let source = "verb main() {\n    erg limit: Int = 10\n    erg other: Int = 20;\n}\n";
    let mut error = failure(source);
    let plain = missing_token_fix(&error, source, 0).expect("a fix");
    error.span = SourceSpan::new(error.span.start + 50, error.span.end + 50);
    let shifted = missing_token_fix(&error, source, 50).expect("a fix");
    assert_eq!(shifted.insertion_point, plain.insertion_point + 50);
}

#[test]
fn the_same_input_gives_the_same_fix_every_time() {
    let source = "verb main() {\n    erg limit: Int = 10\n    erg other: Int = 20;\n}\n";
    let error = failure(source);
    assert_eq!(missing_token_fix(&error, source, 0), missing_token_fix(&error, source, 0));
}

fn parsed(source: &str) -> crate::ast::Program {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty());
    crate::parser::parse(tokens).expect("the source parses")
}

/// REQ-CG-0048
#[test]
fn every_node_has_an_identity_of_its_own_inside_its_owner() {
    let program = parsed(
        "const LIMIT: Int = 3 + 4; \
         pack Frame { erg storage: Array[u8, 2]; layout little; \
             fields { erg marker: u8 at 0; abs _reserved: u8 at 8 = 0; } } \
         role Sized { verb size(abs self: Self) -> Int; } \
         struct Line { erg length: Int, } \
         perform Sized for Line { verb size(abs self: Line) -> Int { return self.length + 1; } } \
         verb longest(abs lines: Array[Line, 2]) -> Int { \
             erg best: Int = 0; \
             for erg index: Int in 0..2 { \
                 if lines[index].length > best { best = lines[index].length; } \
             } \
             return case best { 0 => LIMIT, _ => best, }; \
         }",
    );
    assert_eq!(program.node_identity_faults(), Vec::new());
}

/// REQ-CG-0048
#[test]
fn every_owner_gives_its_identities_from_zero() {
    use crate::ast::{Expr, Stmt, TopLevelDecl};
    let program = parsed(
        "const FIRST: Int = 7; const SECOND: Int = 8; \
         verb one() -> Int { return 1 + 2; } verb other() -> Int { return 1 + 2; }",
    );
    let [
        TopLevelDecl::Constant(first),
        TopLevelDecl::Constant(second),
        TopLevelDecl::Verb(one),
        TopLevelDecl::Verb(other),
    ] = program.declarations.as_slice()
    else {
        panic!("expected two constants and two verbs")
    };
    assert_eq!(first.initializer.id().index(), 0);
    assert_eq!(second.initializer.id().index(), 0);
    let Stmt::Return { value: Some(Expr::Binary { left, .. }), .. } = &one.body.statements[0]
    else {
        panic!("expected a returned sum")
    };
    assert_eq!(left.id().index(), 0);
    // The second verb counts again from zero: its nodes have the identities of the first one's.
    let Stmt::Return { value: Some(Expr::Binary { left, .. }), .. } = &other.body.statements[0]
    else {
        panic!("expected a returned sum")
    };
    assert_eq!(left.id().index(), 0);
    assert_eq!((one.body.id.index(), other.body.id.index()), (4, 4));
    assert_eq!((one.node_ids.count(), other.node_ids.count()), (5, 5));
}
