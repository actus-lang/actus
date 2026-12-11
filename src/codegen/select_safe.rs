//! When an `if` value may be lowered as a select (ADR-0133, REQ-CG-0009).
//!
//! A select computes both branch values before it chooses one. That is only
//! harmless when neither branch has a statement and every branch value is a
//! integer or `Bool` literal, or a comparison of literals and the reads of
//! bindings: nothing the untaken branch holds can index, divide, add, call,
//! print or trap. Every other conditional value is lowered with branches, so
//! that only the taken branch acts; the value of a binding may be one that no
//! select can hold.

use crate::ast::{Block, Expr, IfBranch, Stmt};

/// The only value of a branch that is exactly one expression statement.
fn single_value(block: &Block) -> Option<&Expr> {
    match block.statements.as_slice() {
        [Stmt::Expression { expression, .. }] => Some(expression),
        _ => None,
    }
}

/// Whether a select can hold `value`: a harmless integer or `Bool`.
fn is_selectable(value: &Expr) -> bool {
    match value {
        Expr::Identifier { .. } | Expr::FloatLiteral { .. } | Expr::StringLiteral { .. } => false,
        Expr::Grouping { expression, .. } => is_selectable(expression),
        _ => value.is_harmless_value(),
    }
}

/// REQ-CG-0009: whether the `if` value `expression` has a `then` block and an
/// `else` block that are each one harmless value, so a select may evaluate
/// both.
pub(super) fn selects_safely(expression: &Expr) -> bool {
    let Expr::If { then_branch, else_branch: Some(IfBranch::Block(else_block)), .. } = expression
    else {
        return false;
    };
    [then_branch, else_block]
        .into_iter()
        .all(|block| single_value(block).is_some_and(is_selectable))
}
