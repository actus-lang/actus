// Shared helpers for bounded loop lowering.

use super::super::super::BackendValueType;
use super::super::BackendContractError;
use super::super::contract::unsupported;
use crate::ast::{Argument, Block, CaseBody, Expr, IfBranch, Place, Role, Stmt};
use crate::lexer::SourceSpan;

/// Whether a binding of type `ty` that a loop body assigns or lends as `ins`
/// is carried through the loop's header, back edges and exit. Every value
/// type is: a float, an enum, a `Result`, an `Option` and a niche `Option`
/// left out here kept the value they had before the loop (bug #234).
/// REQ-CG-0023
pub(in crate::codegen::body) fn is_loop_carried_type(ty: BackendValueType) -> bool {
    !matches!(ty, BackendValueType::Unit)
}

/// The backend type of a range binding declared as `name`; `u32` without
/// an annotation.
pub(in crate::codegen::body) fn range_binding_type(
    name: Option<&str>,
    span: SourceSpan,
) -> Result<BackendValueType, BackendContractError> {
    let name = name.unwrap_or("u32");
    let (signed, width) = match crate::ast::primitive_type(name) {
        Some(crate::ast::PrimitiveType::Integer { signed, width }) if width <= 64 => {
            (signed, width)
        }
        _ if name == "Int" => (true, 32),
        _ => return Err(unsupported(span, "range binding must have an integer type")),
    };
    Ok(BackendValueType::Integer { signed, width })
}

pub(in crate::codegen::body) fn index_type_signed(ty: BackendValueType) -> bool {
    matches!(ty, BackendValueType::Integer { signed: true, .. })
}

pub(in crate::codegen::body) fn collect_assignment_names(block: &Block, names: &mut Vec<String>) {
    for statement in &block.statements {
        collect_statement_assignment_names(statement, names);
    }
}

pub(in crate::codegen::body) fn collect_ins_argument_names(block: &Block, names: &mut Vec<String>) {
    for statement in &block.statements {
        collect_statement_ins_argument_names(statement, names);
    }
}

fn collect_statement_ins_argument_names(statement: &Stmt, names: &mut Vec<String>) {
    match statement {
        Stmt::If { condition, then_branch, else_branch, .. } => {
            collect_expression_ins_argument_names(condition, names);
            collect_ins_argument_names(then_branch, names);
            collect_else_ins_argument_names(else_branch.as_ref(), names);
        }
        Stmt::Loop(block) | Stmt::Block(block) => collect_ins_argument_names(block, names),
        Stmt::ForRange { start, end, body, .. } => {
            collect_expression_ins_argument_names(start, names);
            collect_expression_ins_argument_names(end, names);
            collect_ins_argument_names(body, names);
        }
        Stmt::ForArray { collection, body, .. } => {
            collect_expression_ins_argument_names(collection, names);
            collect_ins_argument_names(body, names);
        }
        Stmt::Assignment { target, value, .. } | Stmt::CompoundAssignment { target, value, .. } => {
            for index in target.indexes() {
                collect_expression_ins_argument_names(index, names);
            }
            collect_expression_ins_argument_names(value, names);
        }
        Stmt::Expression { expression, .. }
        | Stmt::OwnerDecl { initializer: expression, .. }
        | Stmt::Return { value: Some(expression), .. } => {
            collect_expression_ins_argument_names(expression, names)
        }
        Stmt::Return { value: None, .. }
        | Stmt::Break { .. }
        | Stmt::Continue { .. }
        | Stmt::Drop { .. } => {}
    }
}

pub(in crate::codegen::body) fn collect_expression_ins_argument_names(
    expression: &Expr,
    names: &mut Vec<String>,
) {
    match expression {
        Expr::Call { arguments, .. } | Expr::Constructor { arguments, .. } => {
            collect_call_ins_argument_names(arguments, names)
        }
        Expr::Binary { left, right, .. } => {
            collect_expression_ins_argument_names(left, names);
            collect_expression_ins_argument_names(right, names);
        }
        Expr::Case { subject, branches, .. } => collect_case_ins_names(subject, branches, names),
        Expr::If { condition, then_branch, else_branch, .. } => {
            collect_expression_ins_argument_names(condition, names);
            collect_ins_argument_names(then_branch, names);
            collect_else_ins_argument_names(else_branch.as_ref(), names);
        }
        Expr::DottedCall { .. } => unreachable!("a dotted call never reaches code generation"),
        _ => {
            for part in expression.evaluated_parts() {
                collect_expression_ins_argument_names(part, names);
            }
        }
    }
}

fn collect_call_ins_argument_names(arguments: &[Argument], names: &mut Vec<String>) {
    for argument in arguments {
        if argument.role == Some(Role::Ins) {
            collect_ins_place_name(argument, names);
        }
        collect_expression_ins_argument_names(&argument.expression, names);
    }
}

fn collect_case_ins_names(
    subject: &Expr,
    branches: &[crate::ast::CaseBranch],
    names: &mut Vec<String>,
) {
    collect_expression_ins_argument_names(subject, names);
    for branch in branches {
        if let Some(guard) = &branch.guard {
            collect_expression_ins_argument_names(guard, names);
        }
        match &branch.body {
            CaseBody::Expression(expression) => {
                collect_expression_ins_argument_names(expression, names)
            }
            CaseBody::Block(block) => collect_ins_argument_names(block, names),
        }
    }
}

fn collect_ins_place_name(argument: &Argument, names: &mut Vec<String>) {
    if let Expr::Identifier { name, .. } = &argument.expression {
        names.push(name.clone());
    }
}

/// The names that `statement` assigns, those that a conditional value in one
/// of its expressions assigns included.
pub(in crate::codegen::body) fn collect_statement_assignment_names(
    statement: &Stmt,
    names: &mut Vec<String>,
) {
    match statement {
        Stmt::Assignment { target, value, .. } | Stmt::CompoundAssignment { target, value, .. } => {
            if let Place::Binding { name, .. } = target {
                names.push(name.clone());
            }
            for index in target.indexes() {
                collect_expression_assignment_names(index, names);
            }
            collect_expression_assignment_names(value, names);
        }
        Stmt::If { condition, then_branch, else_branch, .. } => {
            collect_expression_assignment_names(condition, names);
            collect_assignment_names(then_branch, names);
            collect_else_assignment_names(else_branch.as_ref(), names);
        }
        Stmt::Loop(block) | Stmt::Block(block) => collect_assignment_names(block, names),
        Stmt::ForRange { start, end, body, .. } => {
            collect_expression_assignment_names(start, names);
            collect_expression_assignment_names(end, names);
            collect_assignment_names(body, names)
        }
        Stmt::ForArray { collection, body, .. } => {
            collect_expression_assignment_names(collection, names);
            collect_assignment_names(body, names)
        }
        Stmt::Expression { expression, .. }
        | Stmt::OwnerDecl { initializer: expression, .. }
        | Stmt::Return { value: Some(expression), .. } => {
            collect_expression_assignment_names(expression, names)
        }
        Stmt::Return { value: None, .. }
        | Stmt::Break { .. }
        | Stmt::Continue { .. }
        | Stmt::Drop { .. } => {}
    }
}

/// The names that the conditional values in `expression` assign.
/// REQ-CG-0010
pub(in crate::codegen::body) fn collect_expression_assignment_names(
    expression: &Expr,
    names: &mut Vec<String>,
) {
    match expression {
        Expr::Case { subject, branches, .. } => {
            collect_expression_assignment_names(subject, names);
            for branch in branches {
                match &branch.body {
                    CaseBody::Block(block) => collect_assignment_names(block, names),
                    CaseBody::Expression(expression) => {
                        collect_expression_assignment_names(expression, names)
                    }
                }
            }
        }
        Expr::If { condition, then_branch, else_branch, .. } => {
            collect_expression_assignment_names(condition, names);
            collect_assignment_names(then_branch, names);
            collect_else_assignment_names(else_branch.as_ref(), names);
        }
        Expr::Binary { left, right, .. } => {
            collect_expression_assignment_names(left, names);
            collect_expression_assignment_names(right, names);
        }
        _ => {
            for part in expression.evaluated_parts() {
                collect_expression_assignment_names(part, names);
            }
        }
    }
}

/// The names that the `else` of an `if`, with its `else if` chain, assigns.
/// REQ-CG-0010
pub(in crate::codegen::body) fn collect_else_assignment_names(
    branch: Option<&IfBranch>,
    names: &mut Vec<String>,
) {
    match branch {
        Some(IfBranch::Block(block)) => collect_assignment_names(block, names),
        Some(IfBranch::ElseIf(nested)) => collect_expression_assignment_names(nested, names),
        None => {}
    }
}

/// The names that the `else` of an `if`, with its `else if` chain, lends as
/// `ins` arguments.
/// REQ-CG-0010
pub(in crate::codegen::body) fn collect_else_ins_argument_names(
    branch: Option<&IfBranch>,
    names: &mut Vec<String>,
) {
    match branch {
        Some(IfBranch::Block(block)) => collect_ins_argument_names(block, names),
        Some(IfBranch::ElseIf(nested)) => collect_expression_ins_argument_names(nested, names),
        None => {}
    }
}

/// The names that the arms of a `case` assign, in `names`, and lend as `ins`
/// arguments, in `lent`.
/// REQ-CG-0010
pub(in crate::codegen::body) fn collect_case_branch_names(
    branches: &[crate::ast::CaseBranch],
    names: &mut Vec<String>,
    lent: &mut Vec<String>,
) {
    for branch in branches {
        match &branch.body {
            CaseBody::Block(block) => {
                collect_assignment_names(block, names);
                collect_ins_argument_names(block, lent);
            }
            CaseBody::Expression(expression) => {
                collect_expression_assignment_names(expression, names);
                collect_expression_ins_argument_names(expression, lent);
            }
        }
    }
}
