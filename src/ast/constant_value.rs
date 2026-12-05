//! The value of a compile-time integer constant expression: an integer
//! literal, a constant by name, a grouping, a cast, a unary `-` or `~` and the
//! integer binary operators. Any other expression has no value here.

use super::{BinaryOp, Expr, UnaryOp};

/// REQ-MOD-0014: the value of `expression`, with `constant` giving the value of
/// a constant that the expression names (or `None` when the name is no
/// constant or has no value). Overflow and a negative shift have no value.
pub fn evaluate_constant_expression(
    expression: &Expr,
    constant: &mut dyn FnMut(&str) -> Option<i128>,
) -> Option<i128> {
    match expression {
        Expr::Integer { value, .. } => value.parse().ok(),
        Expr::Identifier { name, .. } => constant(name),
        Expr::Grouping { expression, .. } | Expr::Cast { expression, .. } => {
            evaluate_constant_expression(expression, constant)
        }
        Expr::Unary { operator, expression, .. } => {
            let value = evaluate_constant_expression(expression, constant)?;
            match operator {
                UnaryOp::Negate => value.checked_neg(),
                UnaryOp::BitwiseNot => Some(!value),
                UnaryOp::WrappingNegate | UnaryOp::LogicalNot => None,
            }
        }
        Expr::Binary { left, operator, right, .. } => {
            let left = evaluate_constant_expression(left, constant)?;
            let right = evaluate_constant_expression(right, constant)?;
            apply_binary_operator(*operator, left, right)
        }
        _ => None,
    }
}

fn apply_binary_operator(operator: BinaryOp, left: i128, right: i128) -> Option<i128> {
    match operator {
        BinaryOp::Add => left.checked_add(right),
        BinaryOp::Subtract => left.checked_sub(right),
        BinaryOp::Multiply => left.checked_mul(right),
        BinaryOp::Divide => left.checked_div(right),
        BinaryOp::Remainder => left.checked_rem(right),
        BinaryOp::BitwiseAnd => Some(left & right),
        BinaryOp::BitwiseOr => Some(left | right),
        BinaryOp::BitwiseXor => Some(left ^ right),
        BinaryOp::ShiftLeft => left.checked_shl(u32::try_from(right).ok()?),
        BinaryOp::ShiftRight => left.checked_shr(u32::try_from(right).ok()?),
        _ => None,
    }
}
