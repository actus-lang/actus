//! The branches of a conditional value, as the analyzer of `E1150` reads
//! them (ADR-0133): the statements before the value of each branch, the value
//! and whether the branch ends the path instead of producing one.

use crate::ast::{Block, CaseBody, CaseBranch, Expr, IfBranch, Stmt, UnaryOp};

use super::branch_writes::path_ends;

/// One branch of a conditional value: the statements before its value, its
/// value and whether it ends the verb or the loop instead of producing one.
pub(super) struct Branch<'a> {
    pub(super) statements: &'a [Stmt],
    pub(super) tail: Option<&'a Expr>,
    pub(super) diverges: bool,
    /// The branch is the expression of a `case` arm, not a block.
    pub(super) arm_value: bool,
}

pub(super) fn split_block(block: &Block) -> Branch<'_> {
    match block.statements.split_last() {
        Some((last, _)) if path_ends(last) => {
            Branch { statements: &block.statements, tail: None, diverges: true, arm_value: false }
        }
        Some((Stmt::Expression { expression, .. }, before)) => {
            Branch { statements: before, tail: Some(expression), diverges: false, arm_value: false }
        }
        _ => {
            Branch { statements: &block.statements, tail: None, diverges: false, arm_value: false }
        }
    }
}

/// The branches of an `if` value, following its `else if` chain, and the
/// conditions of the `else if`s.
pub(super) fn if_branches<'a>(expression: &'a Expr) -> (Vec<Branch<'a>>, Vec<&'a Expr>) {
    let mut branches = Vec::new();
    let mut conditions = Vec::new();
    let mut current = Some(expression);
    while let Some(Expr::If { condition, then_branch, else_branch, .. }) = current {
        if !conditions.is_empty() || !branches.is_empty() {
            conditions.push(condition.as_ref());
        }
        branches.push(split_block(then_branch));
        current = match else_branch {
            Some(IfBranch::Block(block)) => {
                branches.push(split_block(block));
                None
            }
            Some(IfBranch::ElseIf(nested)) => Some(nested.as_ref()),
            None => None,
        };
    }
    (branches, conditions)
}

pub(super) fn case_branches(branches: &[CaseBranch]) -> Vec<Branch<'_>> {
    branches
        .iter()
        .map(|branch| match &branch.body {
            CaseBody::Expression(value) => Branch {
                statements: &[],
                tail: Some(value.as_ref()),
                diverges: false,
                arm_value: true,
            },
            CaseBody::Block(block) => split_block(block),
        })
        .collect()
}

/// Whether code generation binds `expression` before its statement: a `case`,
/// or an `if` that a select may not compute (mirrors the rule of the code
/// generator, REQ-CG-0009).
pub(super) fn needs_binding(expression: &Expr) -> bool {
    match expression {
        Expr::Case { .. } => true,
        Expr::If { then_branch, else_branch: Some(IfBranch::Block(else_block)), .. } => ![
            then_branch, else_block,
        ]
        .into_iter()
        .all(|block| matches!(block.statements.as_slice(), [Stmt::Expression { expression, .. }] if is_harmless(expression))),
        _ => true,
    }
}

/// A literal or the read of a binding.
fn is_harmless(expression: &Expr) -> bool {
    match expression {
        Expr::Identifier { .. }
        | Expr::Integer { .. }
        | Expr::BoolLiteral { .. }
        | Expr::FloatLiteral { .. }
        | Expr::StringLiteral { .. } => true,
        Expr::Grouping { expression, .. } => is_harmless(expression),
        Expr::Unary { operator: UnaryOp::Negate, expression, .. } => {
            matches!(expression.as_ref(), Expr::Integer { .. } | Expr::FloatLiteral { .. })
        }
        Expr::Unary { operator: UnaryOp::LogicalNot, expression, .. } => is_harmless(expression),
        _ => false,
    }
}
