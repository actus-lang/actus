//! The positions a `?` may stand in (bug #130). After the normalization of
//! nested `?`s (`nested_tries`, `conditional_tries`) every `?` the lowering
//! supports is the whole value of a statement: an `erg` initializer, an
//! assignment, a `return` or an expression statement, possibly inside the arm
//! of a conditional. Those get their early return with the cleanup the
//! analyzer planned for them (ADR-0125). A `?` left anywhere else, in an
//! argument of a verb, a method or an intrinsic, in a `case` guard or in the
//! index of an assigned element, would not return early, so the program is
//! rejected with `E1016` instead of being lowered wrongly. The fix is to bind
//! the value first, `erg value = load()?;`, and use the binding.

use crate::ast::{Block, CaseBody, CaseBranch, Expr, IfBranch, Place, Program, Stmt, TopLevelDecl};
use crate::lexer::SourceSpan;

/// The first `?` of the normalized `program` that is not the whole value of a
/// statement, with a description of the place it stands in.
/// REQ-TYPE-0010: a `?` that cannot return early from where it stands is rejected with `E1016`.
pub(super) fn misplaced_try(program: &Program) -> Option<(SourceSpan, String)> {
    program.declarations.iter().find_map(|declaration| match declaration {
        TopLevelDecl::Verb(verb) => block_try(&verb.body),
        TopLevelDecl::Perform(perform) => {
            perform.methods.iter().find_map(|method| block_try(&method.body))
        }
        _ => None,
    })
}

/// The first misplaced `?` of `block`.
fn block_try(block: &Block) -> Option<(SourceSpan, String)> {
    block.statements.iter().find_map(statement_try)
}

/// A misplaced `?` of `statement`; a `?` that is the whole value of the
/// statement is in its place, and only its operand is searched.
fn statement_try(statement: &Stmt) -> Option<(SourceSpan, String)> {
    let expression = "an expression";
    match statement {
        Stmt::OwnerDecl { initializer: value, .. } => root_try(value),
        Stmt::Expression { expression: value, .. } | Stmt::Return { value: Some(value), .. } => {
            root_try(value)
        }
        Stmt::Assignment { target, value, .. } => place_try(target).or_else(|| root_try(value)),
        Stmt::CompoundAssignment { target, value, .. } => {
            place_try(target).or_else(|| expression_try(value, expression))
        }
        Stmt::If { condition, then_branch, else_branch, .. } => {
            expression_try(condition, expression)
                .or_else(|| block_try(then_branch))
                .or_else(|| else_branch.as_ref().and_then(branch_try))
        }
        Stmt::Loop(block) | Stmt::Block(block) => block_try(block),
        Stmt::ForRange { start, end, body, .. } => expression_try(start, expression)
            .or_else(|| expression_try(end, expression))
            .or_else(|| block_try(body)),
        Stmt::ForArray { collection, body, .. } => {
            expression_try(collection, expression).or_else(|| block_try(body))
        }
        Stmt::Return { value: None, .. }
        | Stmt::Break { .. }
        | Stmt::Continue { .. }
        | Stmt::Drop { .. } => None,
    }
}

/// A misplaced `?` of the whole value `value` of a statement.
fn root_try(value: &Expr) -> Option<(SourceSpan, String)> {
    match value {
        Expr::Try { expression, .. } => expression_try(expression, "an expression"),
        Expr::If { condition, then_branch, else_branch, .. } => {
            expression_try(condition, "an expression")
                .or_else(|| block_try(then_branch))
                .or_else(|| else_branch.as_ref().and_then(branch_try))
        }
        Expr::Case { subject, branches, .. } => expression_try(subject, "an expression")
            .or_else(|| branches.iter().find_map(case_branch_try)),
        _ => expression_try(value, "an expression"),
    }
}

fn place_try(place: &Place) -> Option<(SourceSpan, String)> {
    match place {
        Place::Binding { .. } => None,
        Place::Field { object, .. } => place_try(object),
        Place::Index { target, index, .. } => {
            place_try(target).or_else(|| expression_try(index, "the index of an assigned element"))
        }
    }
}

fn branch_try(branch: &IfBranch) -> Option<(SourceSpan, String)> {
    match branch {
        IfBranch::Block(block) => block_try(block),
        IfBranch::ElseIf(nested) => root_try(nested),
    }
}

fn case_branch_try(branch: &CaseBranch) -> Option<(SourceSpan, String)> {
    let guard = branch.guard.as_deref();
    guard.and_then(|guard| expression_try(guard, "a `case` guard")).or_else(|| match &branch.body {
        CaseBody::Expression(value) => expression_try(value, "an expression"),
        CaseBody::Block(block) => block_try(block),
    })
}

/// The first `?` inside `expression`, which stands in `place`; the arms of a
/// conditional are blocks whose statements may hold a `?` of their own.
fn expression_try(expression: &Expr, place: &str) -> Option<(SourceSpan, String)> {
    let arguments_of = |name: &str| format!("an argument of `{name}`");
    match expression {
        Expr::Try { span, .. } => Some((*span, place.to_owned())),
        Expr::Call { callee, arguments, .. } => {
            let constructor = callee.starts_with(|first: char| first.is_ascii_uppercase());
            let place = if constructor { place.to_owned() } else { arguments_of(callee) };
            arguments.iter().find_map(|argument| expression_try(&argument.expression, &place))
        }
        Expr::DottedCall { target, name, arguments, .. } => {
            let place = arguments_of(name);
            expression_try(target, &place).or_else(|| {
                arguments.iter().find_map(|argument| expression_try(&argument.expression, &place))
            })
        }
        Expr::Constructor { arguments, .. } => {
            arguments.iter().find_map(|argument| expression_try(&argument.expression, place))
        }
        Expr::StructLit { fields, .. } => {
            fields.iter().find_map(|field| expression_try(&field.value, place))
        }
        Expr::Grouping { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Cast { expression, .. }
        | Expr::Borrow { expression, .. }
        | Expr::FieldAccess { object: expression, .. }
        | Expr::BufferLiteral { length: expression, .. } => expression_try(expression, place),
        Expr::Binary { left, right, .. } | Expr::Index { target: left, index: right, .. } => {
            expression_try(left, place).or_else(|| expression_try(right, place))
        }
        Expr::If { .. } | Expr::Case { .. } => root_try(expression),
        _ => None,
    }
}
