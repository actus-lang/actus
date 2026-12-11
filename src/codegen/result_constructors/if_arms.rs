//! The arms of an `if`: as the value the `if` is expected to be, or as
//! statements of the verb (REQ-TYPE-0015, REQ-CG-0015, BUG-0224).

use std::collections::BTreeMap;

use super::normalize::{Context, normalize_block, normalize_expression, normalize_statement};
use crate::ast::{Block, Expr, IfBranch, Stmt, TypeName};

/// What the arms of an `if` yield: a value expected at a type, or nothing, as
/// statements whose `return` expects the given type.
#[derive(Clone, Copy)]
pub(super) enum IfArms<'a> {
    Value(Option<&'a TypeName>),
    Statements(Option<&'a TypeName>),
}

/// REQ-TYPE-0015, REQ-CG-0015, BUG-0224: the arms of an `if` value yield the
/// value the `if` is expected to be, so a contextual `Ok` or `Err` that an arm
/// yields is built at that type, as it is in a `return` or in the arm of a
/// `case` value. The other statements of an arm, and the arms of an `else if`
/// statement, expect the verb's own return type in a `return`.
pub(super) fn normalize_if(
    condition: &mut Expr,
    then_branch: &mut Block,
    else_branch: &mut Option<IfBranch>,
    arms: IfArms<'_>,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    normalize_expression(condition, None, context, locals);
    normalize_arm(then_branch, arms, context, locals);
    match else_branch {
        Some(IfBranch::Block(block)) => normalize_arm(block, arms, context, locals),
        Some(IfBranch::ElseIf(nested)) => {
            if let Expr::If { condition, then_branch, else_branch, .. } = nested.as_mut() {
                normalize_if(condition, then_branch, else_branch, arms, context, locals);
            }
        }
        None => {}
    }
}

fn normalize_arm(
    block: &mut Block,
    arms: IfArms<'_>,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    match arms {
        IfArms::Value(expected) => normalize_value_block(block, expected, context, locals),
        IfArms::Statements(return_type) => normalize_block(block, return_type, context, locals),
    }
}

/// Normalizes an arm whose last statement is its value, the arm of an `if`
/// value or a `case` value: that value at `expected`, an `if` statement in
/// that place as an `if` value, and every other statement as a statement of
/// the verb, so a `return` in the arm expects the verb's own return type
/// (BUG-0225).
pub(super) fn normalize_value_block(
    block: &mut Block,
    expected: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    let Some((tail, statements)) = block.statements.split_last_mut() else { return };
    for statement in statements {
        normalize_statement(statement, context.return_type, context, locals);
    }
    match tail {
        Stmt::Expression { expression, .. } => {
            normalize_expression(expression, expected, context, locals)
        }
        Stmt::If { condition, then_branch, else_branch, .. } => {
            let arms = IfArms::Value(expected);
            normalize_if(condition, then_branch, else_branch, arms, context, locals);
        }
        statement => normalize_statement(statement, context.return_type, context, locals),
    }
}

/// An `if` statement: its arms are statements whose `return` expects
/// `return_type`, and the arms of an `else if` expect the verb's own return
/// type.
pub(super) fn normalize_if_statement(
    condition: &mut Expr,
    then_branch: &mut Block,
    else_branch: &mut Option<IfBranch>,
    return_type: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    normalize_expression(condition, None, context, locals);
    normalize_block(then_branch, return_type, context, locals);
    match else_branch {
        Some(IfBranch::Block(block)) => normalize_block(block, return_type, context, locals),
        Some(IfBranch::ElseIf(nested)) => {
            if let Expr::If { condition, then_branch, else_branch, .. } = nested.as_mut() {
                let arms = IfArms::Statements(context.return_type);
                normalize_if(condition, then_branch, else_branch, arms, context, locals);
            }
        }
        None => {}
    }
}
