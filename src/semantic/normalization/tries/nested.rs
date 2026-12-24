//! A `?` nested inside an expression (bugs #128, #130), such as
//! `Pair { a: track(), b: load()? }`, `measure(value: parse()?) + 1`,
//! `if ready()? { .. }` or `left && check()?`, leaves the verb in the middle of
//! a statement. Its early return must release every value already evaluated in
//! that statement (ADR-0125), so the statement is rewritten before analysis
//! into the same steps written one per statement: what is written before the
//! `?` is settled, in the order it is written, then the `?` itself is bound to
//! a generated `erg` local, and the statement reads those locals. The order of
//! evaluation does not change (REQ-CG-0038), the locals are ordinary owners,
//! and the exit list of the `?` releases the ones that are live there like any
//! other owner.
//!
//! Operands that are always evaluated are rewritten: the payload of an enum
//! constructor, the fields of a struct literal, the operands of an arithmetic
//! or comparison operator, the left operand of `&&` and `||`, the condition of
//! an `if`, the subject of a `case`, and the operand of a field read, an index,
//! a cast, a borrow or a unary operator.
//!
//! A `?` that runs on one path only, inside an arm of an `if` or a `case` or in
//! the right operand of `&&` or `||`, is not moved out of its path. `l && r`
//! with a `?` in `r` becomes `if l { r } else { false }` (`||` becomes
//! `if l { true } else { r }`), which keeps the short circuit, and the whole
//! conditional is bound to a generated local unless it is already the value of
//! the statement; its arms are then normalized as blocks of their own (see
//! `conditional_tries`), so the `?` is a statement of the arm.
//!
//! The arguments of a verb or a method are not rewritten: an argument must be
//! a place its role binds, so a value produced there, with or without a `?`,
//! keeps its rejection (`try_positions`).

use crate::ast::{Expr, NodeIds, Place, Stmt};
use crate::lexer::SourceSpan;

use crate::semantic::normalization::conditional_reads::chooses_before_index;
use crate::semantic::normalization::evaluation_steps::{PartUse, Steps};

/// Rewrites the nested `?`s of `statement` and adds the statements that must
/// run before it to `steps`. A conditional that is the whole value of the
/// statement keeps its arms when the statement lowers them as blocks: the
/// value of an `erg` binding or, behind its `ref`, of an `abs` binding (bug
/// #216), of a `return` or an expression statement, and the value that a place
/// receives by an assignment, compound or not. The condition of an `if` (with an
/// `else if` that holds a `?` turned into an `else` block first), the bounds of
/// a `for` and its collection are evaluated before anything else of the
/// statement, so every `?` in them is bound.
/// REQ-CLEAN-0042, REQ-CLEAN-0044: settles the operands evaluated before a nested `?`, in
/// evaluation order.
pub(in crate::semantic::normalization) fn hoist_statement(
    statement: &mut Stmt,
    steps: &mut Steps<'_, '_>,
) {
    for value in crate::semantic::normalization::generated_locals::values_mut(statement) {
        split_chosen_operands(value, &mut steps.context.node_ids);
    }
    if let Stmt::CompoundAssignment { .. } = statement {
        separate_compound_assignment(statement, steps);
    }
    match statement {
        Stmt::OwnerDecl { initializer: value, .. } => {
            hoist(super::conditional::observed_conditional(value), true, steps)
        }
        Stmt::Return { value, .. } | Stmt::Expression { expression: value, .. } => {
            hoist(value, true, steps)
        }
        Stmt::Assignment { target, value, .. } => {
            hoist_indexes(target, contains_any_try(value), steps);
            hoist(value, true, steps)
        }
        Stmt::CompoundAssignment { target, value, .. } => {
            hoist_indexes(target, contains_any_try(value), steps);
            hoist_received(value, steps)
        }
        Stmt::If { condition, else_branch, .. } => {
            super::conditional::split_else_if(else_branch, &mut steps.context.node_ids);
            hoist_all(vec![condition], steps)
        }
        Stmt::ForRange { start, end, .. } => hoist_all(vec![start, end.as_mut()], steps),
        Stmt::ForArray { collection, .. } => hoist_all(vec![collection], steps),
        _ => {}
    }
}

/// `target op= value` reads `target` before it evaluates `value`. When a step
/// of `value` runs before the statement and changes what `target` is a part
/// of, or `target` is read through an index, which stops the program outside
/// the element, the statement is written `target = target op value`, whose parts are
/// evaluated in that order. An arm of the conditional that is the whole value runs in the
/// statement, whose lowering keeps the same order.
///
/// REQ-CG-0048: the statement, its target and its value keep their identities. The read of the
/// target is written a second time, so it is a copy with new identities, and the operation is a
/// new node.
/// REQ-CG-0038
fn separate_compound_assignment(statement: &mut Stmt, steps: &mut Steps<'_, '_>) {
    let Stmt::CompoundAssignment { target, operator, value, span, id } = statement else { return };
    let runs_first = match value {
        Expr::If { .. } | Expr::Case { .. } => {
            value.evaluated_parts().into_iter().any(contains_try)
        }
        _ => contains_try(value),
    };
    if !runs_first && !steps.holds_owners(value)
        || !value.changed_bindings().contains(target.root()) && target.indexes().is_empty()
    {
        return;
    }
    hoist_indexes(target, true, steps);
    let mut read = target.to_expr();
    read.renumber(&mut steps.context.node_ids);
    let value = Expr::Binary {
        left: Box::new(read),
        operator: operator.binary_operator(),
        right: Box::new(value.clone()),
        span: *span,
        id: steps.context.node_id(),
    };
    *statement = Stmt::Assignment { target: target.clone(), value, span: *span, id: *id };
}

/// Rewrites every `?` of `value`, which the place of a compound assignment receives: a conditional
/// stays where the program wrote it, so that the place gives a literal in an arm its type, and any
/// other value is settled before the statement.
/// REQ-CLEAN-0047, REQ-TYPE-0056
fn hoist_received(value: &mut Expr, steps: &mut Steps<'_, '_>) {
    match value {
        Expr::If { .. } | Expr::Case { .. } => hoist(value, true, steps),
        _ => hoist_all(vec![value], steps),
    }
}

/// Rewrites every `?` in the indexes of the place `target`, which an
/// assignment evaluates before its value, and settles the indexes before one
/// with a `?`, and all of them when the value becomes a step (`value_steps`).
/// REQ-CG-0038
fn hoist_indexes(target: &mut Place, value_steps: bool, steps: &mut Steps<'_, '_>) {
    let mut indexes = target.indexes_mut();
    for index in &mut indexes {
        rewrite_logical_tries(index, &mut steps.context.node_ids);
    }
    let last = indexes.iter().rposition(|index| contains_try(index));
    let settled = if value_steps { indexes.len() } else { last.unwrap_or(0) };
    for (position, index) in indexes.into_iter().enumerate() {
        hoist_inside(index, &PartUse::Scalar(None), steps);
        if position < settled {
            steps.settle(index, &PartUse::Scalar(None));
        }
    }
}

/// Rewrites every nested `?` of `expression`, the value of a statement. A `?`
/// that is the whole value (`erg x = load()?;`) is already a statement of its
/// own and is kept; only the `?`s inside its operand are rewritten. A
/// conditional that is the whole value is kept as well when
/// `keep_root_conditional` holds, because the statement lowers its arms as
/// blocks; only its condition or subject is rewritten then.
fn hoist(expression: &mut Expr, keep_root_conditional: bool, steps: &mut Steps<'_, '_>) {
    rewrite_logical_tries(expression, &mut steps.context.node_ids);
    match expression {
        Expr::Try { expression: operand, .. } => {
            hoist_inside(operand, &PartUse::Scalar(None), steps)
        }
        Expr::If { .. } | Expr::Case { .. } if keep_root_conditional => {
            hoist_parts(expression, steps)
        }
        _ => hoist_inside(expression, &PartUse::Scalar(None), steps),
    }
}

/// Rewrites every `?` of `expressions`, which a statement evaluates in this
/// order before anything else (an `if` condition, the bounds of a `for`, the
/// value of a compound assignment), including a `?` that is a whole
/// expression.
fn hoist_all(mut expressions: Vec<&mut Expr>, steps: &mut Steps<'_, '_>) {
    for expression in &mut expressions {
        rewrite_logical_tries(expression, &mut steps.context.node_ids);
    }
    let uses = vec![PartUse::Scalar(None); expressions.len()];
    hoist_in_order(expressions, &uses, false, steps);
}

/// Rewrites the nested `?`s of `expression` in evaluation order, binding
/// each one to a generated local. A conditional with a `?` on one of its paths
/// is bound as a whole, after its condition or subject, to a local that takes
/// part as the conditional does (`part_use`): one that stands where a
/// participant is observed only observes.
/// REQ-VIEW-0109
fn hoist_inside(expression: &mut Expr, part_use: &PartUse, steps: &mut Steps<'_, '_>) {
    if !contains_try(expression) {
        return;
    }
    let conditional = has_conditional_try(expression);
    match expression {
        Expr::Try { expression: operand, .. } => {
            hoist_inside(operand, &PartUse::Scalar(None), steps);
            steps.bind(expression);
        }
        _ => hoist_parts(expression, steps),
    }
    if conditional {
        steps.bind_as(expression, part_use);
    }
}

fn hoist_parts(expression: &mut Expr, steps: &mut Steps<'_, '_>) {
    let uses = steps.part_uses(expression);
    let fields = holds_field_values(expression);
    hoist_in_order(try_parts_mut(expression), &uses, fields, steps);
}

/// Rewrites `parts`, evaluated in this order: the parts before the last one
/// that holds a `?` are settled, and the `?`s inside each part are rewritten
/// before it is.
///
/// REQ-CLEAN-0047, REQ-VIEW-0098, BUG-0217: when the parts are the fields
/// of a struct literal or the payload of a constructor (`fields`), a last
/// part that is a conditional with a `?` in an arm stays where the program
/// wrote it, and only its condition or subject is rewritten. The field or
/// payload takes part in the action with its own role: an `abs` field only
/// observes, so a generated `erg` owner of the whole conditional would be a
/// participant that the program never wrote, and it would hide each arm from
/// the field rule. Its arms become blocks of their own (`value_blocks`).
/// REQ-CG-0038
fn hoist_in_order(
    parts: Vec<&mut Expr>,
    uses: &[PartUse],
    fields: bool,
    steps: &mut Steps<'_, '_>,
) {
    let Some(last) = parts.iter().rposition(|part| contains_try(part)) else { return };
    for (index, part) in parts.into_iter().enumerate().take(last + 1) {
        if index == last && fields && is_conditional_with_try(part) {
            hoist_parts(part, steps);
            return;
        }
        hoist_inside(part, &uses[index], steps);
        if index < last {
            steps.settle(part, &uses[index]);
        }
    }
}

/// Whether `expression` is an `if` or a `case` with a `?` in an arm, which
/// stays in place as the value of a field or a payload.
fn is_conditional_with_try(expression: &Expr) -> bool {
    matches!(expression, Expr::If { .. } | Expr::Case { .. }) && has_conditional_try(expression)
}

/// Whether the parts of `expression` are the fields of a struct literal or
/// the payload of a constructor.
fn holds_field_values(expression: &Expr) -> bool {
    match expression {
        Expr::StructLit { .. } | Expr::Constructor { .. } => true,
        Expr::Call { .. } => is_constructor_call(expression),
        _ => false,
    }
}

/// Rewrites `l && r` and `l || r` whose right operand holds a `?` into the
/// `if` that evaluates `r` only on its own path, here and in every operand
/// that is always evaluated.
/// REQ-CLEAN-0046: `l && r` and `l || r` with a `?` in `r` are written as an `if`.
/// REQ-CG-0048: the `if` keeps the identity of the operator, and the operands keep theirs.
fn rewrite_logical_tries(expression: &mut Expr, ids: &mut NodeIds) {
    if let Expr::Binary { left, operator, right, span, id } = expression
        && operator.is_logical()
        && contains_any_try(right)
    {
        let operation = (left.take(), *operator, right.take());
        *expression = Expr::short_circuit(operation, (*span, *id), ids);
    }
    for operand in try_parts_mut(expression) {
        rewrite_logical_tries(operand, ids);
    }
}

/// Rewrites `l && r` and `l || r` whose right operand chooses a value in a step of its own into
/// the `if` that takes the step only on the path of `r`.
/// REQ-CG-0036, REQ-CG-0038
/// REQ-CG-0048: the `if` keeps the identity of the operator, and the operands keep theirs.
fn split_chosen_operands(expression: &mut Expr, ids: &mut NodeIds) {
    if let Expr::Binary { left, operator, right, span, id } = expression
        && operator.is_logical()
        && chooses_before_index(right)
    {
        let operation = (left.take(), *operator, right.take());
        *expression = Expr::short_circuit(operation, (*span, *id), ids);
    }
    for part in expression.evaluated_parts_mut() {
        split_chosen_operands(part, ids);
    }
}

/// Whether `expression` is a call that names a constructor (`Msg.Data(...)`,
/// `Option[T].Some(...)`, named in PascalCase), which takes its payload by
/// value.
fn is_constructor_call(expression: &Expr) -> bool {
    matches!(expression, Expr::Call { callee, .. }
        if callee.starts_with(|first: char| first.is_ascii_uppercase()))
}

/// Whether a `?` in a part of `expression` is rewritten. The arguments of a
/// verb or a method are places that their roles bind, and a value produced in
/// place of one is rejected with or without a `?`, so a `?` there is left for
/// the analyzer to judge as it is. The operand of a `?` is rewritten with the `?`.
fn rewrites_parts(expression: &Expr) -> bool {
    match expression {
        Expr::Call { .. } => is_constructor_call(expression),
        Expr::Try { .. } => false,
        _ => true,
    }
}

/// The parts of `expression` in which a `?` is rewritten, in evaluation order.
fn try_parts_mut(expression: &mut Expr) -> Vec<&mut Expr> {
    if rewrites_parts(expression) { expression.evaluated_parts_mut() } else { Vec::new() }
}

/// Whether `expression` holds a `?` that this rewrite binds: in an operand
/// that is always evaluated, or on one path of a conditional.
fn contains_try(expression: &Expr) -> bool {
    matches!(expression, Expr::Try { .. })
        || has_conditional_try(expression)
        || rewrites_parts(expression) && expression.evaluated_parts().into_iter().any(contains_try)
}

/// Whether `expression` is an `if`, a `case`, `&&` or `||` with a `?` on a
/// path that runs only when it is selected.
pub(super) fn has_conditional_try(expression: &Expr) -> bool {
    match expression {
        Expr::If { then_branch, else_branch, .. } => {
            super::conditional::block_has_try(then_branch)
                || else_branch.as_ref().is_some_and(super::conditional::branch_has_try)
        }
        Expr::Case { branches, .. } => branches.iter().any(super::conditional::case_branch_has_try),
        Expr::Binary { operator, right, .. } if operator.is_logical() => contains_any_try(right),
        _ => false,
    }
}

/// Whether a `?` appears anywhere in `expression`, on any path.
fn contains_any_try(expression: &Expr) -> bool {
    super::conditional::expression_has_try(expression)
}

pub(in crate::semantic) fn expression_span(expression: &Expr) -> SourceSpan {
    crate::semantic::calls::shapes::expression_span(expression)
}
