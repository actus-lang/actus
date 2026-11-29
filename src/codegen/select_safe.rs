//! When an `if` value may be lowered as a select (ADR-0133, REQ-CG-0009).
//!
//! A select computes both branch values before it chooses one. That is only
//! harmless when neither branch has a statement and every branch value is a
//! literal or the read of a binding: nothing the untaken branch holds can
//! read, index, divide, add, call, print or trap. Every other conditional
//! value is lowered with branches, so that only the taken branch acts.

use crate::ast::{Block, Expr, IfBranch, Stmt, UnaryOp};

/// Whether `expression` is a literal or the read of a binding, evaluated
/// without any effect or trap.
pub(super) fn is_harmless_value(expression: &Expr) -> bool {
    match expression {
        Expr::Identifier { .. }
        | Expr::Integer { .. }
        | Expr::BoolLiteral { .. }
        | Expr::FloatLiteral { .. }
        | Expr::StringLiteral { .. } => true,
        Expr::Grouping { expression, .. } => is_harmless_value(expression),
        Expr::Unary { operator: UnaryOp::Negate, expression, .. } => {
            matches!(expression.as_ref(), Expr::Integer { .. } | Expr::FloatLiteral { .. })
        }
        Expr::Unary { operator: UnaryOp::LogicalNot, expression, .. } => {
            is_harmless_value(expression)
        }
        _ => false,
    }
}

/// The only value of a branch that is exactly one expression statement.
fn single_value(block: &Block) -> Option<&Expr> {
    match block.statements.as_slice() {
        [Stmt::Expression { expression, .. }] => Some(expression),
        _ => None,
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
        .all(|block| single_value(block).is_some_and(is_harmless_value))
}
