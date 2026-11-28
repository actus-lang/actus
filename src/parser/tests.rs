//! Unit tests of the parser module: the missing-token fix.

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
