//! The value that an expression writes.

use super::Expr;

impl Expr {
    /// The expression without the parentheses around it.
    pub fn ungrouped(&self) -> &Expr {
        let mut expression = self;
        while let Expr::Grouping { expression: inner, .. } = expression {
            expression = inner;
        }
        expression
    }
}
