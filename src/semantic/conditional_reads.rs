//! A read of a conditional value (ADR-0133, REQ-CG-0036).
//!
//! `(case k { 1 => p, _ => q(), }).count` reads a field of the value of the
//! arm that is taken. The action takes part with that value, so the read
//! belongs to the arm: before analysis the expression is written
//! `case k { 1 => p.count, _ => q().count, }`. Every arm then follows the
//! rules of a read of what the arm names or makes: an owner is only observed
//! by the read of a scalar, a field that is taken leaves its owner, and a
//! value that the arm makes is a temporary of the arm. The same holds for an
//! element, and for a path of both. Only the path is written once for each
//! arm, and a path neither acts nor declares a name.

use crate::ast::{Block, CaseBody, Expr, IfBranch, Program, Rewriting, Stmt};
use crate::lexer::SourceSpan;

use super::calls::shapes::expression_span;
use super::generated_locals::is_pure_scalar;

/// REQ-CG-0036: gives every read of a conditional value in the verbs of
/// `program` to the arms of the conditional.
pub(super) fn distribute_reads(program: &mut Program) {
    program.rewrite(&mut ConditionalReads);
}

struct ConditionalReads;

impl Rewriting for ConditionalReads {
    fn expression(&mut self, expression: &mut Expr) {
        distribute(expression);
    }
}

/// Gives `expression`, when it reads a conditional value, to the arms of it.
fn distribute(expression: &mut Expr) {
    let whole = expression_span(expression);
    let Some(read) = read_value_mut(expression) else { return };
    let placeholder = Expr::BoolLiteral { value: false, span: expression_span(read) };
    let mut conditional = std::mem::replace(read, placeholder);
    let reading = expression.clone();
    each_value(&mut conditional, &mut |value| {
        let span = SourceSpan::new(expression_span(value).start, whole.end);
        let mut read = with_span(reading.clone(), span);
        if let Some(slot) = read_slot(&mut read) {
            *slot = std::mem::replace(value, Expr::BoolLiteral { value: false, span });
        }
        distribute(&mut read);
        *value = read;
    });
    *expression = with_span(conditional, whole);
}

/// The conditional value that `expression` reads, when each arm of it can hold
/// the rest of the expression.
fn read_value_mut(expression: &mut Expr) -> Option<&mut Expr> {
    read_slot(expression).filter(|read| is_conditional_value(read))
}

/// The value that `expression` reads by a path that does not act: the object
/// of a field, and the base of an element whose index only computes a value.
fn read_slot(expression: &mut Expr) -> Option<&mut Expr> {
    match expression {
        Expr::FieldAccess { object, .. } => Some(object),
        Expr::Index { target, index, .. } if is_pure_scalar(index) => Some(target),
        _ => None,
    }
}

/// Whether `expression` is a conditional value: a `case`, or an `if` with an
/// `else`, that yields a value.
fn is_conditional_value(expression: &Expr) -> bool {
    match expression {
        Expr::Case { .. } => true,
        Expr::If { else_branch, .. } => match else_branch {
            Some(IfBranch::Block(_)) => true,
            Some(IfBranch::ElseIf(nested)) => is_conditional_value(nested),
            None => false,
        },
        _ => false,
    }
}

/// Applies `rewrite` to the value that each arm of `conditional` yields. An
/// arm that yields none, because it leaves the verb or the loop, is left as
/// it is.
fn each_value(conditional: &mut Expr, rewrite: &mut dyn FnMut(&mut Expr)) {
    match conditional {
        Expr::If { then_branch, else_branch, .. } => {
            block_value(then_branch, rewrite);
            branch_value(else_branch.as_mut(), rewrite);
        }
        Expr::Case { branches, .. } => {
            for branch in branches {
                match &mut branch.body {
                    CaseBody::Expression(value) => rewrite(value),
                    CaseBody::Block(block) => block_value(block, rewrite),
                }
            }
        }
        _ => {}
    }
}

fn branch_value(branch: Option<&mut IfBranch>, rewrite: &mut dyn FnMut(&mut Expr)) {
    match branch {
        Some(IfBranch::Block(block)) => block_value(block, rewrite),
        Some(IfBranch::ElseIf(nested)) => each_value(nested, rewrite),
        None => {}
    }
}

/// Applies `rewrite` to the value of `block`: its last expression, written
/// without `;`, or the value of an `if` in its place.
fn block_value(block: &mut Block, rewrite: &mut dyn FnMut(&mut Expr)) {
    match block.statements.last_mut() {
        Some(Stmt::Expression { expression, span })
            if span.end == expression_span(expression).end =>
        {
            rewrite(expression);
            *span = SourceSpan::new(span.start, expression_span(expression).end);
        }
        Some(Stmt::If { then_branch, else_branch, .. }) => {
            block_value(then_branch, rewrite);
            branch_value(else_branch.as_mut(), rewrite);
        }
        _ => {}
    }
}

/// `expression`, a read or a conditional, at the span `at`.
fn with_span(mut expression: Expr, at: SourceSpan) -> Expr {
    if let Expr::FieldAccess { span, .. }
    | Expr::Index { span, .. }
    | Expr::If { span, .. }
    | Expr::Case { span, .. } = &mut expression
    {
        *span = at;
    }
    expression
}
