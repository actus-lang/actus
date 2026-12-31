//! Unit tests of what an expression offers before it is judged (REQ-TYPE-0084).

use crate::ast::{Expr, NodeIds, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::NodeYield;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::expression_types::handed_value;

const SPAN: SourceSpan = SourceSpan::new(0, 1);

fn byte() -> Expr {
    let (value, suffix) = ("5".to_owned(), Some("u8".to_owned()));
    Expr::Integer { value, suffix, span: SPAN, id: NodeIds::default().fresh() }
}

fn owned(name: &'static str) -> NodeYield {
    handed_value(&TypeName::builtin(name, Vec::new(), None, SPAN)).expect("a type of the language")
}

/// Judges the byte, which offered `offered` before, and gives its record back.
fn record_after(offered: NodeYield) -> Option<NodeYield> {
    let byte = byte();
    let mut recorded = None;
    let judged = Analyzer::default().record_nodes(|analyzer| {
        analyzer.note_offer(&byte, Some(offered));
        analyzer.settle(&byte);
        recorded = analyzer.recorded(byte.id());
        Ok(())
    });
    assert!(judged.is_ok(), "a byte is judged");
    recorded
}

/// REQ-TYPE-0084
#[test]
fn a_node_offers_what_its_record_says_later() {
    assert_eq!(Analyzer::default().offered(&byte()), Some(owned("u8")));
    assert_eq!(record_after(owned("u8")), Some(owned("u8")));
}

/// REQ-TYPE-0084
#[test]
#[should_panic(expected = "hands over")]
fn a_record_that_contradicts_an_offer_is_a_fault() {
    record_after(owned("Int"));
}
