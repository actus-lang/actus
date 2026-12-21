//! The types, the literals and the arguments that the generated migration verb is made of.

use crate::ast::{Argument, ArgumentRoleResolution, Expr, NodeIds, Role, TypeName};
use crate::lexer::SourceSpan;

pub(super) fn cast_u16(expression: Expr, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Cast {
        expression: Box::new(expression),
        target: type_name("u16", span),
        span,
        id: ids.fresh(),
    }
}

pub(super) fn cast_u8(expression: Expr, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Cast {
        expression: Box::new(expression),
        target: type_name("u8", span),
        span,
        id: ids.fresh(),
    }
}

pub(super) fn cast_i64(expression: Expr, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Cast {
        expression: Box::new(expression),
        target: type_name("i64", span),
        span,
        id: ids.fresh(),
    }
}

pub(super) fn result_type(span: SourceSpan) -> TypeName {
    TypeName::builtin(
        "Result",
        vec![type_name("u32", span), type_name("SerializationError", span)],
        None,
        span,
    )
}

pub(super) fn type_name(name: &str, span: SourceSpan) -> TypeName {
    TypeName::builtin(name, Vec::new(), None, span)
}

pub(super) fn integer(
    value: u64,
    suffix: Option<&str>,
    span: SourceSpan,
    ids: &mut NodeIds,
) -> Expr {
    Expr::Integer {
        value: value.to_string(),
        suffix: suffix.map(str::to_owned),
        span,
        id: ids.fresh(),
    }
}

pub(super) fn identifier(name: &str, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Identifier { name: name.to_owned(), span, id: ids.fresh() }
}

pub(super) fn named(name: &str, role: Role, expression: Expr) -> Argument {
    argument(Some(name), role, expression)
}

pub(super) fn inferred(expression: Expr) -> Argument {
    Argument {
        name: None,
        role: None,
        role_span: None,
        role_resolution: ArgumentRoleResolution::Unspecified,
        expression,
    }
}

pub(super) fn argument(name: Option<&str>, role: Role, expression: Expr) -> Argument {
    Argument {
        name: name.map(str::to_owned),
        role: Some(role),
        role_span: Some(expression_span(&expression)),
        role_resolution: ArgumentRoleResolution::Explicit,
        expression,
    }
}

pub(super) fn expression_span(expression: &Expr) -> SourceSpan {
    match expression {
        Expr::Identifier { span, .. }
        | Expr::Integer { span, .. }
        | Expr::Call { span, .. }
        | Expr::FieldAccess { span, .. }
        | Expr::Constructor { span, .. }
        | Expr::Index { span, .. }
        | Expr::Cast { span, .. }
        | Expr::Binary { span, .. } => *span,
        _ => SourceSpan::new(0, 0),
    }
}
