//! Every name a verb body writes: the bindings it declares and every name it
//! reads, assigns, drops or passes. The compiler names its own locals with a
//! name outside this set, so source code can never name one (ADR-0066).

use std::collections::BTreeSet;

use crate::ast::{Block, CaseBody, Expr, IfBranch, Stmt};

/// REQ-OWN-0066: adds to `names` every name written in `block`.
pub(super) fn collect_written_names(block: &Block, names: &mut BTreeSet<String>) {
    for statement in &block.statements {
        statement_names(statement, names);
    }
}

/// Adds to `names` every name written in `statement`, at every depth.
pub(super) fn statement_names(statement: &Stmt, names: &mut BTreeSet<String>) {
    match statement {
        Stmt::OwnerDecl { name, initializer, .. } => {
            names.insert(name.clone());
            expression_names(initializer, names);
        }
        Stmt::Assignment { target, value, .. } | Stmt::CompoundAssignment { target, value, .. } => {
            expression_names(&target.to_expr(), names);
            expression_names(value, names);
        }
        Stmt::Expression { expression, .. } => expression_names(expression, names),
        Stmt::If { condition, then_branch, else_branch, .. } => {
            expression_names(condition, names);
            collect_written_names(then_branch, names);
            if_branch_names(else_branch.as_ref(), names);
        }
        Stmt::Return { value, .. } => value.iter().for_each(|value| expression_names(value, names)),
        Stmt::Loop(block) | Stmt::Block(block) => collect_written_names(block, names),
        Stmt::ForRange { binding, start, end, body, .. } => {
            names.insert(binding.name.clone());
            expression_names(start, names);
            expression_names(end, names);
            collect_written_names(body, names);
        }
        Stmt::ForArray { binding, collection, body, .. } => {
            names.insert(binding.name.clone());
            expression_names(collection, names);
            collect_written_names(body, names);
        }
        Stmt::Drop { name, .. } => {
            names.insert(name.clone());
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
    }
}

fn if_branch_names(branch: Option<&IfBranch>, names: &mut BTreeSet<String>) {
    match branch {
        Some(IfBranch::Block(block)) => collect_written_names(block, names),
        Some(IfBranch::ElseIf(expression)) => expression_names(expression, names),
        None => {}
    }
}

/// Adds to `names` every name written in `expression`, at every depth.
pub(super) fn expression_names(expression: &Expr, names: &mut BTreeSet<String>) {
    match expression {
        Expr::Identifier { name, .. } => {
            names.insert(name.clone());
        }
        Expr::BufferLiteral { length: inner, .. }
        | Expr::Grouping { expression: inner, .. }
        | Expr::Unary { expression: inner, .. }
        | Expr::Cast { expression: inner, .. }
        | Expr::Borrow { expression: inner, .. }
        | Expr::Try { expression: inner, .. }
        | Expr::FieldAccess { object: inner, .. } => expression_names(inner, names),
        Expr::Binary { left, right, .. } | Expr::Index { target: left, index: right, .. } => {
            expression_names(left, names);
            expression_names(right, names);
        }
        Expr::Call { arguments, .. } | Expr::Constructor { arguments, .. } => {
            arguments.iter().for_each(|argument| expression_names(&argument.expression, names));
        }
        Expr::DottedCall { target, arguments, .. } => {
            expression_names(target, names);
            arguments.iter().for_each(|argument| expression_names(&argument.expression, names));
        }
        Expr::StructLit { fields, .. } => {
            fields.iter().for_each(|field| expression_names(&field.value, names));
        }
        Expr::Case { subject, branches, .. } => {
            expression_names(subject, names);
            for branch in branches {
                branch.guard.iter().for_each(|guard| expression_names(guard, names));
                match &branch.body {
                    CaseBody::Expression(body) => expression_names(body, names),
                    CaseBody::Block(block) => collect_written_names(block, names),
                }
            }
        }
        Expr::If { condition, then_branch, else_branch, .. } => {
            expression_names(condition, names);
            collect_written_names(then_branch, names);
            if_branch_names(else_branch.as_ref(), names);
        }
        Expr::Integer { .. }
        | Expr::BoolLiteral { .. }
        | Expr::FloatLiteral { .. }
        | Expr::StringLiteral { .. } => {}
    }
}
