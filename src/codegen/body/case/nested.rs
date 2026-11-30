use crate::ast::{BinaryOp, Block, CaseBody, CaseBranch, Expr, IfBranch, Stmt};

use super::hoist::Hoister;
use super::hoist_shapes::needs_hoist;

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
    let mut hoister = if matches!(statement, Stmt::OwnerDecl { .. } | Stmt::Assignment { .. }) {
        Hoister::for_value()
    } else {
        Hoister::new()
    };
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
        Stmt::ForRange { .. } => normalize_range(statement, &mut hoister),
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

/// A `for` over a range, with the conditional values of its bounds hoisted.
fn normalize_range(statement: &Stmt, hoister: &mut Hoister) -> Stmt {
    let Stmt::ForRange { binding, start, end, body, span } = statement else {
        return statement.clone();
    };
    let mut bounds = hoister.sequence(&[start, end]).into_iter();
    Stmt::ForRange {
        binding: binding.clone(),
        start: bounds.next().unwrap_or_else(|| start.clone()),
        end: Box::new(bounds.next().unwrap_or_else(|| end.as_ref().clone())),
        body: body.clone(),
        span: *span,
    }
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

/// The block of a branch whose value is its tail expression: its statements
/// are normalized like those of any block, and a conditional value in the tail
/// is bound inside the branch, before the tail, so that it runs only when the
/// branch is taken (REQ-CG-0009, REQ-CG-0011).
pub(super) fn normalize_value_block(block: &Block) -> Block {
    let Some((Stmt::Expression { expression, span }, before)) = block.statements.split_last()
    else {
        return normalize_block(block);
    };
    let mut statements = Vec::new();
    for statement in before {
        normalize_statement(statement, &mut statements);
    }
    let mut hoister = Hoister::new();
    let tail = hoister.tail(expression);
    statements.append(&mut hoister.owners);
    statements.push(Stmt::Expression { expression: tail, span: *span });
    Block { statements, span: block.span }
}

/// The `else` of a conditional value. An `else if` whose condition holds a
/// conditional value becomes an `else` block that binds it, so that the
/// condition is evaluated only when the earlier ones fail.
/// REQ-CG-0009
pub(super) fn normalize_value_if_branch(branch: &IfBranch) -> IfBranch {
    let IfBranch::ElseIf(nested) = branch else {
        let IfBranch::Block(block) = branch else { unreachable!() };
        return IfBranch::Block(normalize_value_block(block));
    };
    match nested.as_ref() {
        Expr::If { condition, span, .. } if needs_hoist(condition) => {
            let tail = Stmt::Expression { expression: nested.as_ref().clone(), span: *span };
            IfBranch::Block(normalize_value_block(&Block { statements: vec![tail], span: *span }))
        }
        Expr::If { condition, then_branch, else_branch, span } => {
            IfBranch::ElseIf(Box::new(Expr::If {
                condition: condition.clone(),
                then_branch: normalize_value_block(then_branch),
                else_branch: else_branch.as_ref().map(normalize_value_if_branch),
                span: *span,
            }))
        }
        other => IfBranch::ElseIf(Box::new(other.clone())),
    }
}

/// The arms of a `case` value. An arm whose value holds a conditional value,
/// a `case` among them, becomes a block that binds it before its tail.
/// REQ-CG-0009
pub(super) fn normalize_case_branches(branches: &[CaseBranch]) -> Vec<CaseBranch> {
    branches
        .iter()
        .map(|branch| {
            let body = match &branch.body {
                CaseBody::Block(block) => CaseBody::Block(normalize_value_block(block)),
                CaseBody::Expression(value) if needs_hoist(value) => {
                    let tail =
                        Stmt::Expression { expression: value.as_ref().clone(), span: branch.span };
                    let block = Block { statements: vec![tail], span: branch.span };
                    CaseBody::Block(normalize_value_block(&block))
                }
                other => other.clone(),
            };
            CaseBranch { body, ..branch.clone() }
        })
        .collect()
}
