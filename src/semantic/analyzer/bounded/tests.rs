//! The facts of a unit are complete or the compiler stops: a contract is proven of them.

use super::super::Analyzer;

/// REQ-EFF-0004, REQ-CG-0093
#[test]
#[should_panic(expected = "internal compiler error: the body `turn` has no records")]
fn a_body_without_records_ends_the_build() {
    let source = "meta realtime\nverb turn(erg by: Int) -> Int { return turn(by: by); }";
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    let program = crate::parser::parse(tokens).expect("the fixture parses");
    // The analyzer has judged nothing, so it holds no record of the body.
    Analyzer::default().unit_facts(&program);
}
