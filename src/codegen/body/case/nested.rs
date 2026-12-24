use crate::ast::{
    Block, CaseBody, CaseBranch, CompoundAssignmentOp, Expr, IfBranch, NodeId, NodeIds, Place, Stmt,
};
use crate::lexer::SourceSpan;

use super::super::BackendExpressionProvider;
use super::hoist::Hoister;
use super::hoist_shapes::{lends_named_part, needs_step};

/// Hoist the conditional values nested inside the expressions of a block
/// (ADR-0133): each statement keeps only the conditional that is its whole
/// value, and the others are bound before it.
///
/// REQ-CG-0048: a statement or an expression that is only written again keeps
/// its identity, and each node that the hoisting adds takes a new one from
/// `ids`, the identities that follow those of the verb being lowered.
pub(in crate::codegen::body) fn normalize_block<P: BackendExpressionProvider>(
    provider: &P,
    block: &Block,
    ids: &mut NodeIds,
) -> Block {
    let mut statements = Vec::new();
    for statement in reached(&block.statements) {
        normalize_statement(provider, statement, &mut statements, ids);
    }
    Block { statements, span: block.span, id: block.id }
}

/// The statements of a block that control reaches: none after the first one
/// that leaves it.
fn reached(statements: &[Stmt]) -> &[Stmt] {
    let leaves = statements.iter().position(|statement| {
        matches!(statement, Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. })
    });
    leaves.map_or(statements, |last| &statements[..=last])
}

fn normalize_statement<P: BackendExpressionProvider>(
    provider: &P,
    statement: &Stmt,
    output: &mut Vec<Stmt>,
    ids: &mut NodeIds,
) {
    let mut hoister = if matches!(statement, Stmt::OwnerDecl { .. } | Stmt::Assignment { .. }) {
        Hoister::for_value(provider, ids)
    } else {
        Hoister::new(provider, ids)
    };
    let rewritten = match statement {
        Stmt::Return { value: expression, span, id } => {
            Stmt::Return { value: hoister.whole_value(expression), span: *span, id: *id }
        }
        Stmt::OwnerDecl { initializer, .. } => {
            let mut declaration = statement.clone();
            if let Stmt::OwnerDecl { initializer: value, .. } = &mut declaration {
                *value = hoister.whole_value(initializer);
            }
            declaration
        }
        Stmt::Assignment { target, value, span, id } => {
            let root = matches!(value, Expr::Case { .. });
            let (target, value) = hoister.assignment(target, value, root);
            let value = hoister.received(value, *span);
            Stmt::Assignment { target, value, span: *span, id: *id }
        }
        Stmt::CompoundAssignment { target, operator, value, span, id } => {
            normalize_compound_assignment(&mut hoister, (target, *operator, value), (*span, *id))
        }
        Stmt::If { .. } => normalize_if(statement, &mut hoister),
        Stmt::Expression { expression, span, id } => {
            normalize_discarded(expression, (*span, *id), &mut hoister)
        }
        Stmt::ForRange { .. } => normalize_range(statement, &mut hoister),
        Stmt::ForArray { binding, collection, body, span, id } => Stmt::ForArray {
            binding: binding.clone(),
            collection: hoister.expression(collection),
            body: body.clone(),
            span: *span,
            id: *id,
        },
        _ => statement.clone(),
    };
    output.append(&mut hoister.owners);
    output.push(rewritten);
}

/// `target op= value` reads `target` before `value` is evaluated. When a step
/// that evaluates `value` changes what `target` is a part of, or `target` is
/// read through an index, which stops the program outside the element, the
/// statement is `target = target op value`, whose parts are evaluated in that order.
///
/// REQ-CG-0048: the statement, at `span` with the identity `id`, keeps that identity in either
/// form. The read of the target is written a second time, so it is a copy with new identities,
/// and the operation is a new node.
/// REQ-CG-0038
fn normalize_compound_assignment<P: BackendExpressionProvider>(
    hoister: &mut Hoister<'_, P>,
    (target, operator, value): (&Place, CompoundAssignmentOp, &Expr),
    (span, id): (SourceSpan, NodeId),
) -> Stmt {
    let settles = value.changed_bindings().contains(target.root()) || !target.indexes().is_empty();
    if !settles || !(needs_step(value) || lends_named_part(target, value)) {
        let (target, value) = hoister.assignment(target, value, false);
        return Stmt::CompoundAssignment { target, operator, value, span, id };
    }
    let target = hoister.settled_place(target);
    let mut read = target.to_expr();
    read.renumber(hoister.ids);
    let value = Expr::Binary {
        left: Box::new(read),
        operator: operator.binary_operator(),
        right: Box::new(value.clone()),
        span,
        id: hoister.ids.fresh(),
    };
    let (target, value) = hoister.assignment(&target, &value, false);
    Stmt::Assignment { target, value, span, id }
}

/// An expression whose value nothing receives, at `span` with the identity `id`. An `&&` or an
/// `||` is the `if` that evaluates its right operand only when the left one does not decide, so
/// it is made that `if` first, and is then the statement that every discarded `if` is.
/// REQ-CG-0009, REQ-CG-0065
fn normalize_discarded<P: BackendExpressionProvider>(
    expression: &Expr,
    (span, id): (SourceSpan, NodeId),
    hoister: &mut Hoister<'_, P>,
) -> Stmt {
    let mut expression = expression.clone();
    hoister.branch_on_operator(&mut expression, true);
    if matches!(expression, Expr::If { .. }) {
        return normalize_if(&Stmt::Expression { expression, span, id }, hoister);
    }
    Stmt::Expression { expression: hoister.whole_value(&expression), span, id }
}

/// An `if` statement, with the conditional values of its condition hoisted and its `else if`
/// made an `else` block. An `if` value that nothing receives, as in an arm of a `case`
/// statement, is the statement it is: each arm runs its own statements, and what its last one
/// gives is discarded there.
/// REQ-CG-0065
fn normalize_if<P: BackendExpressionProvider>(
    statement: &Stmt,
    hoister: &mut Hoister<'_, P>,
) -> Stmt {
    let (condition, then_branch, else_branch, span, id) = match statement {
        Stmt::If { condition, then_branch, else_branch, span, id } => {
            (condition, then_branch, else_branch, *span, *id)
        }
        Stmt::Expression {
            expression: Expr::If { condition, then_branch, else_branch, span, id, .. },
            ..
        } => (condition.as_ref(), then_branch, else_branch, *span, *id),
        _ => return statement.clone(),
    };
    Stmt::If {
        condition: normalize_condition(condition, hoister),
        then_branch: then_branch.clone(),
        else_branch: else_branch.as_ref().map(|branch| else_block(branch, hoister.ids)),
        span,
        id,
    }
}

/// A `for` over a range, with the conditional values of its bounds hoisted.
fn normalize_range<P: BackendExpressionProvider>(
    statement: &Stmt,
    hoister: &mut Hoister<'_, P>,
) -> Stmt {
    let Stmt::ForRange { binding, start, end, body, span, id } = statement else {
        return statement.clone();
    };
    let mut bounds = hoister.sequence(&[start, end]).into_iter();
    Stmt::ForRange {
        binding: binding.clone(),
        start: bounds.next().unwrap_or_else(|| start.clone()),
        end: Box::new(bounds.next().unwrap_or_else(|| end.as_ref().clone())),
        body: body.clone(),
        span: *span,
        id: *id,
    }
}

/// The condition of an `if` statement. `&&` and `||` stay operators, which the
/// `if` lowering branches on, unless the right operand holds a conditional
/// value that must run only when the left one does not decide, or changes a
/// binding on the path that runs it.
/// REQ-CG-0009, REQ-CG-0010
pub(super) fn normalize_condition<P: BackendExpressionProvider>(
    condition: &Expr,
    hoister: &mut Hoister<'_, P>,
) -> Expr {
    match condition {
        Expr::Binary { left, operator, right, span, id }
            if operator.is_logical()
                && !needs_step(right)
                && right.changed_bindings().is_empty() =>
        {
            Expr::Binary {
                left: Box::new(normalize_condition(left, hoister)),
                operator: *operator,
                right: Box::new(normalize_condition(right, hoister)),
                span: *span,
                id: *id,
            }
        }
        _ => hoister.expression(condition),
    }
}

/// The `else` of an `if` statement. An `else if` is an `else` block with an
/// `if` statement in it: its condition is evaluated only when the earlier ones
/// fail, and its branches meet where that statement ends.
///
/// REQ-CG-0048: the `if` keeps its identity as a statement; the block that holds it is a new node.
/// REQ-CG-0010
fn else_block(branch: &IfBranch, ids: &mut NodeIds) -> IfBranch {
    let IfBranch::ElseIf(nested) = branch else { return branch.clone() };
    let Expr::If { condition, then_branch, else_branch, span, id, .. } = nested.as_ref() else {
        return branch.clone();
    };
    let statement = Stmt::If {
        condition: condition.as_ref().clone(),
        then_branch: then_branch.clone(),
        else_branch: else_branch.clone(),
        span: *span,
        id: *id,
    };
    IfBranch::Block(Block { statements: vec![statement], span: *span, id: ids.fresh() })
}

/// The block of a branch whose value is its tail expression: its statements
/// are normalized like those of any block, and a conditional value in the tail
/// is bound inside the branch, before the tail, so that it runs only when the
/// branch is taken (REQ-CG-0009, REQ-CG-0011).
pub(super) fn normalize_value_block<P: BackendExpressionProvider>(
    provider: &P,
    block: &Block,
    ids: &mut NodeIds,
) -> Block {
    let Some((last, before)) = reached(&block.statements).split_last() else {
        return normalize_block(provider, block, ids);
    };
    let Some((expression, span, id)) = block_value(last, ids) else {
        return normalize_block(provider, block, ids);
    };
    let mut statements = Vec::new();
    for statement in before {
        normalize_statement(provider, statement, &mut statements, ids);
    }
    let mut hoister = Hoister::new(provider, ids);
    let tail = hoister.tail(&expression);
    statements.append(&mut hoister.owners);
    statements.push(Stmt::Expression { expression: tail, span, id });
    Block { statements, span: block.span, id: block.id }
}

/// The value of a value block that ends in `last`, with the span and the identity of the
/// statement that hands it over: the expression of an expression statement, or an `if`
/// statement whose arms hand the value over (REQ-OWN-0111, REQ-TYPE-0055), as the `if` value
/// that it is. An `if` statement that leaves in every arm hands nothing over.
/// REQ-CG-0048: the `if` keeps its identity; the statement that reads its value is new.
fn block_value(last: &Stmt, ids: &mut NodeIds) -> Option<(Expr, SourceSpan, NodeId)> {
    match last {
        Stmt::Expression { expression, span, id } => Some((expression.clone(), *span, *id)),
        Stmt::If { span, .. } => last.if_value().map(|value| (value, *span, ids.fresh())),
        _ => None,
    }
}

/// The `else` of a conditional value. An `else if` whose condition holds a
/// conditional value becomes an `else` block that binds it, so that the
/// condition is evaluated only when the earlier ones fail.
/// REQ-CG-0009
pub(super) fn normalize_value_if_branch<P: BackendExpressionProvider>(
    provider: &P,
    branch: &IfBranch,
    ids: &mut NodeIds,
) -> IfBranch {
    let IfBranch::ElseIf(nested) = branch else {
        let IfBranch::Block(block) = branch else { unreachable!() };
        return IfBranch::Block(normalize_value_block(provider, block, ids));
    };
    match nested.as_ref() {
        Expr::If { condition, span, .. } if needs_step(condition) => {
            let expression = nested.as_ref().clone();
            let tail = Stmt::Expression { expression, span: *span, id: ids.fresh() };
            let block = Block { statements: vec![tail], span: *span, id: ids.fresh() };
            IfBranch::Block(normalize_value_block(provider, &block, ids))
        }
        Expr::If { condition, then_branch, else_branch, reads, span, id } => {
            IfBranch::ElseIf(Box::new(Expr::If {
                condition: condition.clone(),
                then_branch: normalize_value_block(provider, then_branch, ids),
                else_branch: else_branch
                    .as_ref()
                    .map(|branch| normalize_value_if_branch(provider, branch, ids)),
                reads: *reads,
                span: *span,
                id: *id,
            }))
        }
        other => IfBranch::ElseIf(Box::new(other.clone())),
    }
}

/// The arms of a `case` value. An arm whose value holds a conditional value,
/// a `case` among them, becomes a block that binds it before its tail.
/// REQ-CG-0009
pub(super) fn normalize_case_branches<P: BackendExpressionProvider>(
    provider: &P,
    branches: &[CaseBranch],
    ids: &mut NodeIds,
) -> Vec<CaseBranch> {
    branches
        .iter()
        .map(|branch| {
            let body = match &branch.body {
                CaseBody::Block(block) => {
                    CaseBody::Block(normalize_value_block(provider, block, ids))
                }
                CaseBody::Expression(value) if needs_step(value) => {
                    let expression = value.as_ref().clone();
                    let tail = Stmt::Expression { expression, span: branch.span, id: ids.fresh() };
                    let block =
                        Block { statements: vec![tail], span: branch.span, id: ids.fresh() };
                    CaseBody::Block(normalize_value_block(provider, &block, ids))
                }
                other => other.clone(),
            };
            CaseBranch { body, ..branch.clone() }
        })
        .collect()
}
