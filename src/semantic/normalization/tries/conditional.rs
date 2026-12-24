//! The arms of a conditional that holds a `?` (bug #130). An arm of an `if` or
//! a `case` runs only when it is selected, so a `?` inside it cannot be moved
//! in front of the conditional (`nested_tries`). Instead the arm is made a
//! block whose `?`s are statements of their own: an arm written as an
//! expression becomes a block, the value of the arm is bound to a generated
//! `erg` local when it holds a `?` (`{ erg v = load()?; v }`), and the block is
//! then normalized like any other block, which rewrites the `?`s nested in that
//! value. An `else if` whose condition or arms hold a `?` becomes an `else`
//! block holding the inner `if`, so its condition is evaluated, and its `?`
//! returns early, only when the earlier conditions failed.
//!
//! The lowering gives every such statement `?` its early return with the exit
//! list the analyzer planned for it (ADR-0125), on both back ends.

use crate::ast::{Argument, Block, CaseBody, CaseBranch, Expr, IfBranch, NodeIds, Role, Stmt};
use crate::lexer::SourceSpan;

use crate::semantic::normalization::conditional_reads::{chooses_before_index, observes_an_arm};
use crate::semantic::normalization::evaluation_steps::Steps;
use crate::semantic::normalization::generated_locals::NormalizationContext;

/// The blocks of the conditional values in the expressions of `statement`,
/// which the caller normalizes like any other block, with the arms that hold
/// a `?` prepared.
///
/// The arms of a value an owner receives (`erg x = if ..`, `x = case ..`),
/// or that code generation binds first, as one that stands in an argument, a
/// field or a payload (`nested_tries::hoist_in_order`), are lowered statement
/// by statement into the block that ends with the value, so their value is
/// bound when it is a `?`. The arms of a returned value or of a `case`
/// statement are lowered as blocks of their own; their statements are only
/// normalized, and a conditional written as an arm is prepared in the same
/// way.
/// REQ-CLEAN-0047, REQ-CLEAN-0048, BUG-0217: a conditional with a `?` in an arm is bound as a
/// whole and each arm becomes a block of its own.
pub(in crate::semantic::normalization) fn value_blocks<'a>(
    statement: &'a mut Stmt,
    context: &mut NormalizationContext<'_>,
) -> Vec<&'a mut Block> {
    let mut blocks = Vec::new();
    match statement {
        Stmt::OwnerDecl { initializer, .. } => {
            nested_arms(observed_conditional(initializer), true, context, &mut blocks)
        }
        Stmt::Return { value, .. } => nested_arms(value, false, context, &mut blocks),
        Stmt::Expression { expression: value, .. } => {
            let linear = observes_an_arm(value);
            nested_arms(value, linear, context, &mut blocks)
        }
        statement => {
            for value in crate::semantic::normalization::generated_locals::values_mut(statement) {
                nested_arms(value, true, context, &mut blocks);
            }
        }
    }
    blocks
}

/// The blocks of the `else if` chain `nested` of an `if` statement.
pub(in crate::semantic::normalization) fn arm_blocks<'a>(
    nested: &'a mut Expr,
    context: &mut NormalizationContext<'_>,
) -> Vec<&'a mut Block> {
    let mut blocks = Vec::new();
    nested_arms(nested, false, context, &mut blocks);
    blocks
}

/// Collects the blocks of `expression`, when it is a conditional value, and of
/// every conditional value inside it.
fn nested_arms<'a>(
    expression: &'a mut Expr,
    linear: bool,
    context: &mut NormalizationContext<'_>,
    blocks: &mut Vec<&'a mut Block>,
) {
    match expression {
        Expr::If { .. } | Expr::Case { .. } => {
            conditional_arms(expression, linear, context, blocks)
        }
        Expr::Binary { left, right, .. } => {
            nested_arms(left, true, context, blocks);
            nested_arms(right, true, context, blocks);
        }
        _ => {
            for part in expression.evaluated_parts_mut() {
                nested_arms(part, true, context, blocks);
            }
        }
    }
}

/// REQ-CLEAN-0047, REQ-CLEAN-0082, BUG-0216: the conditional that an `abs` binding observes,
/// written behind the `ref` of its initializer (`abs view = ref if c { load()? } else { .. }`),
/// is the whole value of the binding like the conditional of an `erg` binding. Its arms stay
/// where the program wrote them, so the binding judges what each arm leaves it holding (ADR-0146
/// [B8]) instead of observing a generated `erg` owner of the whole conditional. Any other
/// initializer is returned unchanged.
pub(super) fn observed_conditional(initializer: &mut Expr) -> &mut Expr {
    let observed = matches!(initializer, Expr::Borrow { expression, .. }
        if matches!(ungrouped(expression), Expr::If { .. } | Expr::Case { .. }));
    if !observed {
        return initializer;
    }
    let Expr::Borrow { expression, .. } = initializer else { unreachable!("checked above") };
    let mut inner = expression.as_mut();
    while let Expr::Grouping { expression, .. } = inner {
        inner = expression.as_mut();
    }
    inner
}

/// `expression` without the parentheses around it.
fn ungrouped(mut expression: &Expr) -> &Expr {
    while let Expr::Grouping { expression: inner, .. } = expression {
        expression = inner;
    }
    expression
}

/// Collects the arm blocks of the conditional `root` into `arms`, preparing
/// those of one with a `?` as `value_blocks` describes.
fn conditional_arms<'a>(
    root: &'a mut Expr,
    linear: bool,
    context: &mut NormalizationContext<'_>,
    arms: &mut Vec<&'a mut Block>,
) {
    let linear = linear && expression_has_try(root);
    match root {
        Expr::If { condition, then_branch, else_branch, .. } => {
            nested_arms(condition, true, context, arms);
            split_else_if_value(else_branch, linear, &mut context.node_ids);
            arms.push(prepare_arm(then_branch, linear, context));
            match else_branch {
                Some(IfBranch::Block(block)) => arms.push(prepare_arm(block, linear, context)),
                Some(IfBranch::ElseIf(nested)) => conditional_arms(nested, linear, context, arms),
                None => {}
            }
        }
        Expr::Case { subject, branches, .. } => {
            nested_arms(subject, true, context, arms);
            for branch in branches {
                case_arm(branch, linear, context, arms);
            }
        }
        _ => {}
    }
}

/// The blocks of one arm of a `case`. An arm written as an expression that
/// holds a `?` becomes a block, and so does one that has made an owner when a
/// part of it leaves (GitHub issue #300): the owner is bound in the arm that makes it.
///
/// REQ-CLEAN-0048, REQ-CLEAN-0091
/// REQ-CG-0048: the value of the arm keeps its identity; the block and its
/// statement are new nodes.
fn case_arm<'a>(
    branch: &'a mut CaseBranch,
    linear: bool,
    context: &mut NormalizationContext<'_>,
    arms: &mut Vec<&'a mut Block>,
) {
    if let CaseBody::Expression(value) = &mut branch.body {
        let conditional = matches!(value.as_ref(), Expr::If { .. } | Expr::Case { .. });
        let tries = expression_has_try(value) && (linear || !conditional);
        let leaves = Steps { context: &mut *context, statements: Vec::new() }.holds_owners(value);
        if tries || leaves || chooses_before_index(value) {
            let span = super::nested::expression_span(value);
            let expression = value.as_ref().clone();
            let statement = Stmt::Expression { expression, span, id: context.node_id() };
            let block = Block { statements: vec![statement], span, id: context.node_id() };
            branch.body = CaseBody::Block(block);
        }
    }
    match &mut branch.body {
        CaseBody::Expression(value) => nested_arms(value, linear, context, arms),
        CaseBody::Block(block) => arms.push(prepare_arm(block, linear, context)),
    }
}

/// An arm block as it is normalized: with its value bound when the arm is
/// lowered statement by statement.
fn prepare_arm<'a>(
    block: &'a mut Block,
    linear: bool,
    context: &mut NormalizationContext<'_>,
) -> &'a mut Block {
    if linear { bind_tail(block, context) } else { block }
}

/// Binds the value of the arm `block`, its tail expression, to a generated
/// local when it is a `?` or a conditional with a `?` on one of its paths, so
/// the `?` is a statement of the arm. A `?` nested deeper in the value is
/// bound when the arm is normalized, and the value stays the tail. The local observes a value
/// that an arm observes.
///
/// REQ-CG-0048: the tail stays the statement it was and the value keeps its
/// identity; the declaration of the local and the read of it are new nodes.
/// REQ-VIEW-0109
fn bind_tail<'a>(block: &'a mut Block, context: &mut NormalizationContext<'_>) -> &'a mut Block {
    value_tail(block, &mut context.node_ids);
    if let Some(Stmt::Expression { expression, span, id }) = block.statements.last()
        && (matches!(expression, Expr::Try { .. })
            || super::nested::has_conditional_try(expression)
                && !observes_an_arm(&mut expression.clone()))
    {
        let (initializer, span, tail) = (expression.clone(), *span, *id);
        let at = super::nested::expression_span(&initializer);
        let name = context.generated_name();
        *block.statements.last_mut().expect("the tail of the arm") = Stmt::OwnerDecl {
            origin: crate::ast::BindingOrigin::Analysis,
            role: Role::Erg,
            name: name.clone(),
            ty: None,
            resolved_type: None,
            initializer,
            span: at,
            id: context.node_id(),
        };
        let read = Expr::Identifier { name, span, id: context.node_id() };
        block.statements.push(Stmt::Expression { expression: read, span, id: tail });
    }
    block
}

/// Writes the `if` with a `?` that ends the arm `block` as the value it is: a block arm of a `case`
/// ends in the statement `if c { load()?; } else { .. }`, and what that `if` yields is what the
/// arm hands over. An arm that leaves on every path hands nothing over and stays as it is.
/// REQ-CLEAN-0096
fn value_tail(block: &mut Block, ids: &mut NodeIds) {
    let yields = matches!(block.statements.last(), Some(tail @ Stmt::If { .. })
        if statement_try_span(tail).is_some());
    if yields && !block.always_leaves() {
        write_as_value(block, ids);
    }
}

/// Writes the statement that ends `block` as the value of the block, in the form that the parser
/// gives the arms of an `if` expression: an `if` statement becomes an expression whose arms end in
/// values, and the statement of an expression ends where the expression ends, without its `;`.
/// REQ-CLEAN-0096
///
/// REQ-CG-0048: the `if` keeps its identity as the value; the statement that holds it is a new
/// node.
fn write_as_value(block: &mut Block, ids: &mut NodeIds) {
    let Some(tail) = block.statements.last_mut() else { return };
    if let Stmt::Expression { expression, span, .. } = tail {
        *span = super::nested::expression_span(expression);
        return;
    }
    let Stmt::If { condition, mut then_branch, mut else_branch, span, id } = tail.clone() else {
        return;
    };
    write_as_value(&mut then_branch, ids);
    let mut inner = else_branch.as_mut();
    while let Some(branch) = inner {
        inner = match branch {
            IfBranch::Block(arm) => {
                write_as_value(arm, ids);
                None
            }
            IfBranch::ElseIf(nested) => match nested.as_mut() {
                Expr::If { then_branch, else_branch, .. } => {
                    write_as_value(then_branch, ids);
                    else_branch.as_mut()
                }
                _ => None,
            },
        };
    }
    let condition = Box::new(condition);
    let expression = Expr::If { condition, then_branch, else_branch, reads: 0, span, id };
    *tail = Stmt::Expression { expression, span, id: ids.fresh() };
}

/// Turns `else if c { .. }` into `else { if c { .. } }` when the inner `if`
/// holds a `?` anywhere, so the inner `if` is a statement of a block that is
/// normalized like any other.
/// REQ-CLEAN-0049: an `else if` that holds a `?` becomes an `else` block holding the inner `if`.
/// REQ-CG-0048: the inner `if` keeps its identity as a statement; the block is a new node.
pub(super) fn split_else_if(else_branch: &mut Option<IfBranch>, ids: &mut NodeIds) {
    let Some(IfBranch::ElseIf(nested)) = else_branch else { return };
    let Expr::If { condition, then_branch, else_branch: inner, span, id, .. } =
        nested.as_ref().clone()
    else {
        return;
    };
    let acts = condition.may_leave() || chooses_before_index(&condition);
    if !expression_has_try(nested) && !acts {
        return;
    }
    let statement = Stmt::If { condition: *condition, then_branch, else_branch: inner, span, id };
    let block = Block { statements: vec![statement], span, id: ids.fresh() };
    *else_branch = Some(IfBranch::Block(block));
}

/// REQ-CLEAN-0049, BUG-0219: the `else if` of a conditional whose value an owner receives is
/// split only when its condition holds a `?`, which must run only when the earlier conditions
/// failed; a `?` in its arms stays in an arm of the chain, which `conditional_arms` prepares like
/// any other. A split `else if` becomes an `else` block whose value is the inner `if`, so the
/// block yields what the inner `if` yields; as a statement the inner `if` would yield nothing, and
/// the branches would disagree on their type.
///
/// The same holds for a condition that chooses a value in a step of its own (REQ-CG-0036).
fn split_else_if_value(else_branch: &mut Option<IfBranch>, linear: bool, ids: &mut NodeIds) {
    let Some(IfBranch::ElseIf(nested)) = else_branch else { return };
    let Expr::If { condition, .. } = nested.as_ref() else { return };
    let tries = linear && expression_has_try(condition);
    if !tries && !chooses_before_index(condition) {
        return;
    }
    split_else_if(else_branch, ids);
    if let Some(IfBranch::Block(block)) = else_branch {
        write_as_value(block, ids);
    }
}

/// Whether a `?` appears anywhere in `expression`, on any path, including the
/// arms of a conditional and the arguments of a call.
pub(super) fn expression_has_try(expression: &Expr) -> bool {
    expression_try_span(expression).is_some()
}

/// Whether a `?` appears anywhere in the statements of `block`.
pub(super) fn block_has_try(block: &Block) -> bool {
    block.statements.iter().find_map(statement_try_span).is_some()
}

/// Whether a `?` appears anywhere in the `else` branch `branch`.
pub(super) fn branch_has_try(branch: &IfBranch) -> bool {
    branch_try_span(branch).is_some()
}

/// Whether a `?` appears anywhere in the guard or the body of `branch`.
pub(super) fn case_branch_has_try(branch: &CaseBranch) -> bool {
    case_branch_try_span(branch).is_some()
}

/// The span of the first `?` of `expression`, on any path.
fn expression_try_span(expression: &Expr) -> Option<SourceSpan> {
    let each = |arguments: &[Argument]| {
        arguments.iter().find_map(|argument| expression_try_span(&argument.expression))
    };
    match expression {
        Expr::Try { span, .. } => Some(*span),
        Expr::Grouping { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Cast { expression, .. }
        | Expr::Borrow { expression, .. }
        | Expr::FieldAccess { object: expression, .. }
        | Expr::BufferLiteral { length: expression, .. } => expression_try_span(expression),
        Expr::Binary { left, right, .. } | Expr::Index { target: left, index: right, .. } => {
            expression_try_span(left).or_else(|| expression_try_span(right))
        }
        Expr::Call { arguments, .. } | Expr::Constructor { arguments, .. } => each(arguments),
        Expr::DottedCall { target, arguments, .. } => {
            expression_try_span(target).or_else(|| each(arguments))
        }
        Expr::StructLit { fields, .. } => {
            fields.iter().find_map(|field| expression_try_span(&field.value))
        }
        Expr::If { condition, then_branch, else_branch, .. } => expression_try_span(condition)
            .or_else(|| then_branch.statements.iter().find_map(statement_try_span))
            .or_else(|| else_branch.as_ref().and_then(branch_try_span)),
        Expr::Case { subject, branches, .. } => {
            expression_try_span(subject).or_else(|| branches.iter().find_map(case_branch_try_span))
        }
        _ => None,
    }
}

fn branch_try_span(branch: &IfBranch) -> Option<SourceSpan> {
    match branch {
        IfBranch::Block(block) => block.statements.iter().find_map(statement_try_span),
        IfBranch::ElseIf(nested) => expression_try_span(nested),
    }
}

fn case_branch_try_span(branch: &CaseBranch) -> Option<SourceSpan> {
    branch.guard.as_deref().and_then(expression_try_span).or_else(|| match &branch.body {
        CaseBody::Expression(expression) => expression_try_span(expression),
        CaseBody::Block(block) => block.statements.iter().find_map(statement_try_span),
    })
}

/// The span of the first `?` of `statement`, in any position.
pub(super) fn statement_try_span(statement: &Stmt) -> Option<SourceSpan> {
    let block = |block: &Block| block.statements.iter().find_map(statement_try_span);
    match statement {
        Stmt::OwnerDecl { initializer: value, .. }
        | Stmt::Expression { expression: value, .. }
        | Stmt::Return { value, .. } => expression_try_span(value),
        Stmt::Assignment { target, value, .. } | Stmt::CompoundAssignment { target, value, .. } => {
            target.indexes().into_iter().chain([value]).find_map(expression_try_span)
        }
        Stmt::If { condition, then_branch, else_branch, .. } => expression_try_span(condition)
            .or_else(|| block(then_branch))
            .or_else(|| else_branch.as_ref().and_then(branch_try_span)),
        Stmt::Loop(body) | Stmt::Block(body) => block(body),
        Stmt::ForRange { start, end, body, .. } => {
            expression_try_span(start).or_else(|| expression_try_span(end)).or_else(|| block(body))
        }
        Stmt::ForArray { collection, body, .. } => {
            expression_try_span(collection).or_else(|| block(body))
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Drop { .. } => None,
    }
}
