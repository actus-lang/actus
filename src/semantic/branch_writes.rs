//! The writes of a branch of an `if` value to the scalar participants that
//! were declared outside it (bug #146, ADR-0133, `E1150`).
//!
//! Code generation does not yet merge a scalar that the branches of an `if`
//! value change: the state of the participant after the conditional would be
//! the state left by the last branch lowered, not by the branch taken. The
//! writes are an assignment, a compound assignment and an `ins` loan of the
//! scalar, which the called verb changes and gives back.

use std::collections::HashSet;

use crate::ast::{Block, Expr, IfBranch, Place, Role, Stmt};

/// How a branch writes a binding declared outside it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WriteKind {
    Assignment,
    Compound,
    Loan,
}

/// Whether `statement` ends the path it stands on: nothing after it runs, so
/// a branch that ends in it leaves no state to merge.
pub(super) fn path_ends(statement: &Stmt) -> bool {
    matches!(statement, Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. })
}

/// The first scalar of `scalars` that the `statements` of a branch write, by
/// assignment, compound assignment or `ins` loan. A plain assignment is not
/// reported when `returned` holds: the conditional is the value of a `return`,
/// where code generation keeps the assigned state.
/// REQ-DIAG-0010: the writes that an `if` value cannot make yet.
pub(super) fn outer_scalar_write(
    statements: &[Stmt],
    scalars: &HashSet<String>,
    returned: bool,
) -> Option<String> {
    let mut writes = Vec::new();
    for statement in statements {
        collect_writes(statement, scalars, &mut writes);
    }
    writes
        .into_iter()
        .find(|(kind, _)| !(returned && *kind == WriteKind::Assignment))
        .map(|(_, name)| name)
}

/// The writes of `statement` to scalar bindings declared before it.
fn collect_writes(
    statement: &Stmt,
    scalars: &HashSet<String>,
    writes: &mut Vec<(WriteKind, String)>,
) {
    match statement {
        Stmt::Assignment { target: Place::Binding { name, .. }, value, .. } => {
            if scalars.contains(name) {
                writes.push((WriteKind::Assignment, name.clone()));
            }
            collect_loans(value, scalars, writes);
        }
        Stmt::CompoundAssignment { target: Place::Binding { name, .. }, value, .. } => {
            if scalars.contains(name) {
                writes.push((WriteKind::Compound, name.clone()));
            }
            collect_loans(value, scalars, writes);
        }
        Stmt::Expression { expression: value, .. } | Stmt::OwnerDecl { initializer: value, .. } => {
            collect_loans(value, scalars, writes);
        }
        Stmt::If { then_branch, else_branch, .. } => {
            collect_block_writes(then_branch, scalars, writes);
            if let Some(IfBranch::Block(block)) = else_branch {
                collect_block_writes(block, scalars, writes);
            }
        }
        Stmt::Loop(body) | Stmt::Block(body) => collect_block_writes(body, scalars, writes),
        _ => {}
    }
}

/// The writes of a nested block, unless it ends the path.
fn collect_block_writes(
    block: &Block,
    scalars: &HashSet<String>,
    writes: &mut Vec<(WriteKind, String)>,
) {
    if !block.statements.last().is_some_and(path_ends) {
        for statement in &block.statements {
            collect_writes(statement, scalars, writes);
        }
    }
}

/// The `ins` loans of scalar bindings in the calls of `expression`.
fn collect_loans(
    expression: &Expr,
    scalars: &HashSet<String>,
    writes: &mut Vec<(WriteKind, String)>,
) {
    let arguments = match expression {
        Expr::Call { arguments, .. } | Expr::MethodCall { arguments, .. } => arguments,
        _ => return,
    };
    for argument in arguments {
        match (&argument.role, &argument.expression) {
            (Some(Role::Ins), Expr::Identifier { name, .. }) if scalars.contains(name) => {
                writes.push((WriteKind::Loan, name.clone()));
            }
            (_, nested) => collect_loans(nested, scalars, writes),
        }
    }
}
