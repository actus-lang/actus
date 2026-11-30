//! The shapes that the hoisting pass looks at (ADR-0133): which expressions
//! hold a conditional value that a select may not compute, which have an
//! effect, which arguments may be bound, and the small rewrites of operands,
//! places and logical operators that the pass applies.

use crate::ast::{Argument, BinaryOp, Block, Expr, IfBranch, Place, Role, Stmt};
use crate::codegen::select_safe::selects_safely;
use crate::lexer::SourceSpan;

pub(super) fn two(parts: Vec<Expr>) -> [Expr; 2] {
    let mut parts = parts.into_iter();
    [parts.next().expect("two operands"), parts.next().expect("two operands")]
}

pub(super) fn collect_indices<'a>(target: &'a Place, indices: &mut Vec<&'a Expr>) {
    match target {
        Place::Binding { .. } => {}
        Place::Field { object, .. } => collect_indices(object, indices),
        Place::Index { target, index, .. } => {
            collect_indices(target, indices);
            indices.push(index);
        }
    }
}

/// `target` with its index expressions replaced by `values`, in the order
/// `collect_indices` found them.
pub(super) fn replace_indices(target: &Place, values: &mut impl Iterator<Item = Expr>) -> Place {
    match target {
        Place::Binding { .. } => target.clone(),
        Place::Field { object, field, span } => Place::Field {
            object: Box::new(replace_indices(object, values)),
            field: field.clone(),
            span: *span,
        },
        Place::Index { target, span, .. } => {
            let inner = replace_indices(target, values);
            let index = values.next().expect("one value per index");
            Place::Index { target: Box::new(inner), index: Box::new(index), span: *span }
        }
    }
}

/// Whether a conditional value that a select may not compute, or any `case`,
/// is evaluated as part of `expression`; a conditional inside a branch is
/// handled where the branch is.
pub(super) fn needs_hoist(expression: &Expr) -> bool {
    match expression {
        Expr::Case { .. } => true,
        Expr::If { condition, .. } => !selects_safely(expression) || needs_hoist(condition),
        Expr::Binary { left, right, .. } | Expr::Index { target: left, index: right, .. } => {
            needs_hoist(left) || needs_hoist(right)
        }
        Expr::Grouping { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Cast { expression, .. }
        | Expr::Borrow { expression, .. }
        | Expr::BufferLiteral { length: expression, .. }
        | Expr::FieldAccess { object: expression, .. } => needs_hoist(expression),
        Expr::Call { arguments, .. } | Expr::Constructor { arguments, .. } => {
            arguments.iter().any(|argument| needs_hoist(&argument.expression))
        }
        Expr::MethodCall { receiver, arguments, .. } => {
            needs_hoist(receiver)
                || arguments.iter().any(|argument| needs_hoist(&argument.expression))
        }
        Expr::StructLit { fields, .. } => fields.iter().any(|field| needs_hoist(&field.value)),
        _ => false,
    }
}

/// Whether evaluating `expression` can have an effect, read a binding that a
/// branch writes or trap: everything but a literal, a binding read, a struct
/// literal or a borrow.
pub(super) fn is_effectful(expression: &Expr) -> bool {
    matches!(
        expression,
        Expr::Call { .. }
            | Expr::MethodCall { .. }
            | Expr::Constructor { .. }
            | Expr::Binary { .. }
            | Expr::Unary { .. }
            | Expr::Cast { .. }
            | Expr::Index { .. }
            | Expr::FieldAccess { .. }
            | Expr::If { .. }
            | Expr::Case { .. }
    )
}

/// An argument that may be bound to a temporary: a value, not a place that
/// the call borrows, lends or moves out of a binding.
pub(super) fn argument_is_bindable(argument: &Argument) -> bool {
    match &argument.role {
        None => true,
        Some(Role::Erg | Role::Dat) => {
            matches!(
                argument.expression,
                Expr::Call { .. } | Expr::MethodCall { .. } | Expr::Constructor { .. }
            )
        }
        Some(Role::Abs | Role::Ins) => false,
    }
}

/// `left && right` as `if left { right } else { false }`, and `left || right`
/// as `if left { true } else { right }`.
pub(super) fn logical_as_if(
    left: &Expr,
    operator: BinaryOp,
    right: &Expr,
    span: SourceSpan,
) -> Expr {
    let (then_value, else_value) = match operator {
        BinaryOp::LogicalAnd => (right.clone(), Expr::BoolLiteral { value: false, span }),
        _ => (Expr::BoolLiteral { value: true, span }, right.clone()),
    };
    let branch =
        |expression| Block { statements: vec![Stmt::Expression { expression, span }], span };
    Expr::If {
        condition: Box::new(left.clone()),
        then_branch: branch(then_value),
        else_branch: Some(IfBranch::Block(branch(else_value))),
        span,
    }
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
        | Expr::MethodCall { span, .. }
        | Expr::Constructor { span, .. }
        | Expr::StructLit { span, .. }
        | Expr::FieldAccess { span, .. }
        | Expr::Index { span, .. }
        | Expr::Case { span, .. }
        | Expr::If { span, .. } => *span,
    }
}
