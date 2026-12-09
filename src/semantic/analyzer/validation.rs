use crate::ast::{Block, BuiltinType, Expr, Stmt, TypeName};
use crate::lexer::SourceSpan;

use super::super::errors::{RealtimeError, SemanticError, SemanticErrorKind};
use super::Analyzer;

impl Analyzer {
    pub(crate) fn reject_restricted_float(&self, span: SourceSpan) -> Result<(), SemanticError> {
        if self.current_deterministic {
            return Err(SemanticError {
                kind: SemanticErrorKind::DeterministicFloatingPoint,
                span,
            });
        }
        if self.current_realtime {
            return Err(SemanticError {
                kind: SemanticErrorKind::Realtime(RealtimeError::FloatingPoint),
                span,
            });
        }
        Ok(())
    }

    pub(super) fn require_buffer_length(&self, expression: &Expr) -> Result<(), SemanticError> {
        if self.expression_type(expression) == Some(BuiltinType::Int) {
            return self.validate_default_integer_literal(expression);
        }
        Err(SemanticError {
            kind: SemanticErrorKind::InvalidIntrinsicArgument {
                callee: "Buffer".to_owned(),
                parameter: "length".to_owned(),
            },
            span: expression_span(expression),
        })
    }
}

pub(crate) fn try_type_mismatch(
    span: SourceSpan,
    expected: &TypeName,
    found: &str,
) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::TypeMismatch {
            callee: "?".to_owned(),
            parameter: "Result".to_owned(),
            expected: canonical_type_name(expected),
            found: found.to_owned(),
        },
        span,
    }
}

pub(crate) fn canonical_type_name(type_name: &TypeName) -> String {
    let role = type_name
        .reference_role
        .as_ref()
        .map(|role| match role {
            crate::ast::Role::Abs => "abs ",
            crate::ast::Role::Ins => "ins ",
            crate::ast::Role::Erg => "erg ",
            crate::ast::Role::Dat => "dat ",
        })
        .unwrap_or("");
    if type_name.arguments.is_empty() {
        return format!("{role}{}", type_name.name);
    }
    format!(
        "{role}{}[{}]",
        type_name.name,
        type_name.arguments.iter().map(canonical_type_name).collect::<Vec<_>>().join(",")
    )
}

pub(crate) fn type_contains_float(type_name: &TypeName) -> bool {
    matches!(type_name.name.as_str(), "f32" | "f64")
        || type_name.arguments.iter().any(type_contains_float)
}

pub(crate) fn type_name_text_contains_float(type_name: &str) -> bool {
    type_name.split([' ', '[', ']', ',']).any(|part| matches!(part, "f32" | "f64"))
}

pub(super) fn block_guarantees_return(block: &Block) -> bool {
    block.statements.iter().any(statement_guarantees_return)
}

pub(crate) fn is_origin_return_expression(expression: &Expr) -> bool {
    match expression {
        Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
            is_origin_return_expression(expression)
        }
        Expr::Call { .. } => true,
        Expr::Constructor { arguments, .. } => !arguments.is_empty(),
        _ => false,
    }
}

fn statement_guarantees_return(statement: &Stmt) -> bool {
    match statement {
        Stmt::Return { .. } => true,
        Stmt::Loop(block) => loop_guarantees_return(block),
        Stmt::Block(block) => block_guarantees_return(block),
        Stmt::Expression { expression, .. } => case_guarantees_return(expression),
        Stmt::If { then_branch, else_branch, .. } => {
            block_guarantees_return(then_branch)
                && else_branch.as_ref().is_some_and(|branch| match branch {
                    crate::ast::IfBranch::Block(block) => block_guarantees_return(block),
                    crate::ast::IfBranch::ElseIf(expression) => {
                        matches!(expression.as_ref(), crate::ast::Expr::If { .. })
                    }
                })
        }
        _ => false,
    }
}

/// A `case` covers every value of its subject, so a statement `case` whose every branch is a block
/// that returns returns on every path (ADR-0052, BUG-0258).
fn case_guarantees_return(expression: &Expr) -> bool {
    let Expr::Case { branches, .. } = expression else { return false };
    !branches.is_empty()
        && branches.iter().all(|branch| match &branch.body {
            crate::ast::CaseBody::Block(block) => block_guarantees_return(block),
            crate::ast::CaseBody::Expression(_) => false,
        })
}

fn loop_guarantees_return(block: &Block) -> bool {
    !contains_loop_break(block)
}

fn contains_loop_break(block: &Block) -> bool {
    block.statements.iter().any(|statement| match statement {
        Stmt::Break { .. } => true,
        Stmt::Block(nested) => contains_loop_break(nested),
        Stmt::If { then_branch, else_branch, .. } => {
            contains_loop_break(then_branch)
                || else_branch.as_ref().is_some_and(|branch| match branch {
                    crate::ast::IfBranch::Block(block) => contains_loop_break(block),
                    crate::ast::IfBranch::ElseIf(_) => false,
                })
        }
        Stmt::Loop(_) => false,
        _ => false,
    })
}

pub(crate) fn expression_span(expression: &Expr) -> SourceSpan {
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
