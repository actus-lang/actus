//! Parentheses (ADR-0044, REQ-PARSE-0006): they say which operands an operator
//! takes, and the parsed expression says that already. A program is analysed
//! and lowered as if it had none, so a participant in parentheses, `(a)` or
//! `(a.b).c`, takes part in an action like the participant itself.

use crate::ast::{Expr, Program, Rewriting, Stmt};
use crate::parser::expression_span;

/// Removes the parentheses around every expression of `program`.
/// REQ-PARSE-0006
pub(super) fn remove_parentheses(program: &mut Program) {
    program.rewrite(&mut Parentheses);
}

struct Parentheses;

impl Rewriting for Parentheses {
    /// The value of a block ends where its statement ends, and one that is
    /// discarded ends before the `;`: an expression that loses its
    /// parentheses stays the one or the other.
    fn statement(&mut self, statement: &mut Stmt) {
        if let Stmt::Expression { expression, span } = statement
            && span.end == expression_span(expression).end
        {
            span.end = expression_span(expression.ungrouped()).end;
        }
    }

    fn expression(&mut self, expression: &mut Expr) {
        while let Expr::Grouping { expression: inner, span } = expression {
            let placeholder = Expr::BoolLiteral { value: false, span: *span };
            *expression = std::mem::replace(inner, placeholder);
        }
    }
}
