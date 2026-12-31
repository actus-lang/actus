//! Unit tests of what a rule is answered about a node (REQ-CG-0079).

use crate::ast::{Expr, Holding, NodeIds, UnaryOp};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;

use super::NodeYield;
use super::tests::owned;

const SPAN: SourceSpan = SourceSpan::new(0, 1);

fn number(ids: &mut NodeIds, suffix: Option<&str>) -> Expr {
    Expr::Integer {
        value: "5".to_owned(),
        suffix: suffix.map(str::to_owned),
        span: SPAN,
        id: ids.fresh(),
    }
}

/// REQ-CG-0079, REQ-CG-0055
#[test]
fn an_open_literal_answers_by_its_form() {
    let mut ids = NodeIds::default();
    let analyzer = Analyzer::default();
    let digits = number(&mut ids, None);
    let float =
        Expr::FloatLiteral { value: "1.5".to_owned(), suffix: None, span: SPAN, id: ids.fresh() };
    let negated = Expr::Unary {
        operator: UnaryOp::Negate,
        expression: Box::new(digits.clone()),
        span: SPAN,
        id: ids.fresh(),
    };
    for (literal, name) in [(&digits, "Int"), (&negated, "Int"), (&float, "f64")] {
        let answered = analyzer.type_of(literal).expect("a literal is a value");
        assert_eq!(NodeYield::Value(answered), owned(name));
        assert_eq!(answered.holding, Holding::Owned);
    }
}

/// REQ-CG-0079
#[test]
#[should_panic(expected = "REQ-CG-0079")]
fn a_node_is_not_asked_before_the_analysis_has_finished_it() {
    let literal = number(&mut NodeIds::default(), Some("u8"));
    let _ = Analyzer::default().type_of(&literal);
}
