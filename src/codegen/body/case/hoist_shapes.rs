//! The shapes that the hoisting pass looks at (ADR-0133): which parts of an
//! expression have to become steps of their own.

use crate::ast::{Expr, Place};
use crate::codegen::select_safe::selects_safely;
use crate::lexer::SourceSpan;

/// Whether `expression` holds a part that has to become a step of its own: a
/// conditional value that a select may not compute, any `case`, an `&&` or an
/// `||` whose right operand may not be evaluated on both paths, or a part that
/// lends what a part before it names. A part inside a branch of a conditional
/// is handled where the branch is.
pub(super) fn needs_step(expression: &Expr) -> bool {
    match expression {
        Expr::Case { .. } => true,
        Expr::If { condition, .. } => !selects_safely(expression) || needs_step(condition),
        Expr::Binary { left, operator, right, .. } if operator.is_logical() => {
            needs_step(left) || !right.is_harmless_value()
        }
        _ => {
            lends_named_participant(expression)
                || expression.evaluated_parts().into_iter().any(needs_step)
        }
    }
}

/// Whether a part of `expression` lends, or takes over, a participant that a
/// part before it names: an argument with a role, or the place an index
/// reads. A box is the address of its block, so the block that the earlier
/// part names may end while the later one acts.
/// REQ-CG-0039
fn lends_named_participant(expression: &Expr) -> bool {
    let named: Vec<(&Expr, bool)> = match expression {
        Expr::Call { arguments, .. } => arguments
            .iter()
            .map(|argument| (&argument.expression, argument.role.is_some()))
            .collect(),
        Expr::Index { target, index, .. } => vec![(target, true), (index, false)],
        _ => return false,
    };
    named.iter().enumerate().any(|(index, (part, names))| {
        let Some(root) = part.place_root().filter(|_| *names) else { return false };
        named[index + 1..].iter().any(|(later, _)| changes_by_acting(later, root))
    })
}

/// Whether `part` is more than the place `root` and evaluating it changes
/// `root`.
fn changes_by_acting(part: &Expr, root: &str) -> bool {
    part.place_root().is_none() && part.changed_bindings().contains(root)
}

/// Whether evaluating `value` changes the participant that the assigned
/// `target` is a part of.
/// REQ-CG-0039
pub(super) fn lends_named_part(target: &Place, value: &Expr) -> bool {
    !matches!(target, Place::Binding { .. }) && value.changed_bindings().contains(target.root())
}

pub(super) fn expression_span(expression: &Expr) -> SourceSpan {
    match expression {
        Expr::Identifier { span, .. }
        | Expr::Integer { span, .. }
        | Expr::BoolLiteral { span, .. }
        | Expr::BufferLiteral { span, .. }
        | Expr::FloatLiteral { span, .. }
        | Expr::StringLiteral { span, .. }
        | Expr::Grouping { span, .. }
        | Expr::Unary { span, .. }
        | Expr::Cast { span, .. }
        | Expr::Binary { span, .. }
        | Expr::Borrow { span, .. }
        | Expr::Try { span, .. }
        | Expr::Call { span, .. }
        | Expr::DottedCall { span, .. }
        | Expr::Constructor { span, .. }
        | Expr::StructLit { span, .. }
        | Expr::FieldAccess { span, .. }
        | Expr::Index { span, .. }
        | Expr::Case { span, .. }
        | Expr::If { span, .. } => *span,
    }
}
