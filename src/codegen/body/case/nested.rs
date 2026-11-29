use crate::ast::{BinaryOp, Block, Expr, IfBranch, Stmt};

use super::hoist::{Hoister, needs_hoist};

/// Hoist the conditional values nested inside the expressions of a block
/// (ADR-0133): each statement keeps only the conditional that is its whole
/// value, and the others are bound before it.
pub(in crate::codegen::body) fn normalize_block(block: &Block) -> Block {
    let mut statements = Vec::new();
    for statement in &block.statements {
        normalize_statement(statement, &mut statements);
    }
    Block { statements, span: block.span }
}

fn normalize_statement(statement: &Stmt, output: &mut Vec<Stmt>) {
    let mut hoister = Hoister::new();
    let rewritten = match statement {
        Stmt::Return { value: Some(expression), span } => {
            Stmt::Return { value: Some(hoister.expression(expression, true, true)), span: *span }
        }
        Stmt::OwnerDecl { role, name, ty, resolved_type, initializer, span } => Stmt::OwnerDecl {
            role: role.clone(),
            name: name.clone(),
            ty: ty.clone(),
            resolved_type: resolved_type.clone(),
            initializer: hoister.expression(initializer, true, true),
            span: *span,
        },
        Stmt::Assignment { target, value, span } => {
            let root = matches!(value, Expr::Case { .. });
            let (target, value) = hoister.assignment(target, value, root);
            Stmt::Assignment { target, value, span: *span }
        }
        Stmt::CompoundAssignment { target, operator, value, span } => {
            let (target, value) = hoister.assignment(target, value, false);
            Stmt::CompoundAssignment { target, operator: *operator, value, span: *span }
        }
        Stmt::Expression { expression, span } => {
            Stmt::Expression { expression: hoister.expression(expression, true, true), span: *span }
        }
        Stmt::If { condition, then_branch, else_branch, span } => Stmt::If {
            condition: normalize_condition(condition, &mut hoister),
            then_branch: normalize_block(then_branch),
            else_branch: else_branch.as_ref().map(normalize_if_branch),
            span: *span,
        },
        Stmt::ForRange { binding, start, end, body, span } => {
            let mut bounds = hoister.sequence(&[start, end]).into_iter();
            Stmt::ForRange {
                binding: binding.clone(),
                start: bounds.next().unwrap_or_else(|| start.clone()),
                end: Box::new(bounds.next().unwrap_or_else(|| end.as_ref().clone())),
                body: body.clone(),
                span: *span,
            }
        }
        Stmt::ForArray { binding, collection, body, span } => Stmt::ForArray {
            binding: binding.clone(),
            collection: hoister.expression(collection, false, false),
            body: body.clone(),
            span: *span,
        },
        _ => statement.clone(),
    };
    output.append(&mut hoister.owners);
    output.push(rewritten);
}

/// The condition of an `if` statement. `&&` and `||` stay operators, which the
/// `if` lowering branches on, unless the right operand holds a conditional
/// value that must run only when the left one does not decide.
fn normalize_condition(condition: &Expr, hoister: &mut Hoister) -> Expr {
    match condition {
        Expr::Binary { left, operator, right, span }
            if matches!(operator, BinaryOp::LogicalAnd | BinaryOp::LogicalOr)
                && !needs_hoist(right) =>
        {
            Expr::Binary {
                left: Box::new(normalize_condition(left, hoister)),
                operator: *operator,
                right: Box::new(normalize_condition(right, hoister)),
                span: *span,
            }
        }
        _ => hoister.expression(condition, false, true),
    }
}

/// The `else` of an `if` statement. The condition of an `else if` is evaluated
/// only when the earlier ones fail, so one that holds a conditional value
/// becomes an `else` block with an `if` statement in it.
fn normalize_if_branch(branch: &IfBranch) -> IfBranch {
    match branch {
        IfBranch::Block(block) => IfBranch::Block(normalize_block(block)),
        IfBranch::ElseIf(nested) => match nested.as_ref() {
            Expr::If { condition, then_branch, else_branch, span } if needs_hoist(condition) => {
                let statement = Stmt::If {
                    condition: condition.as_ref().clone(),
                    then_branch: then_branch.clone(),
                    else_branch: else_branch.clone(),
                    span: *span,
                };
                let block = Block { statements: vec![statement], span: *span };
                IfBranch::Block(normalize_block(&block))
            }
            Expr::If { condition, then_branch, else_branch, span } => {
                IfBranch::ElseIf(Box::new(Expr::If {
                    condition: condition.clone(),
                    then_branch: normalize_block(then_branch),
                    else_branch: else_branch.as_ref().map(normalize_if_branch),
                    span: *span,
                }))
            }
            other => IfBranch::ElseIf(Box::new(other.clone())),
        },
    }
}
