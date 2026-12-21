use crate::ast::{
    Argument, ArgumentRoleResolution, DeclarationIdentity, DispatchMode, Expr, NodeIds, Param,
    Role, StructFieldInit, TypeName,
};
use crate::lexer::SourceSpan;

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

/// REQ-CG-0044: the place of the statement `number` of a verb that is generated for the
/// contract at `span`. What the analysis finds at a statement is looked up by its span, so no
/// two statements of a generated verb share one.
pub(super) fn statement_span(span: SourceSpan, number: usize) -> SourceSpan {
    SourceSpan::new(span.start, span.end + 1 + number)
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

pub(super) fn inferred_argument(expression: Expr) -> Argument {
    Argument {
        name: None,
        role: None,
        role_span: None,
        role_resolution: ArgumentRoleResolution::Unspecified,
        expression,
    }
}

pub(super) fn identifier(name: &str, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Identifier { name: name.to_owned(), span, id: ids.fresh() }
}

pub(super) fn type_name(name: &str, span: SourceSpan) -> TypeName {
    assert!(is_builtin(name), "internal compiler error: generated type `{name}` is not builtin");
    TypeName::builtin(name, Vec::new(), None, span)
}

pub(super) fn type_name_with_identity(
    name: &str,
    identity: Option<&DeclarationIdentity>,
    span: SourceSpan,
) -> TypeName {
    match identity {
        Some(identity) => TypeName::resolved(identity.clone(), name, Vec::new(), None, span),
        None => type_name(name, span),
    }
}

pub(super) fn result_type(value: &str, span: SourceSpan) -> TypeName {
    TypeName::builtin(
        "Result",
        vec![type_name(value, span), type_name("SerializationError", span)],
        None,
        span,
    )
}

pub(super) fn result_type_with_value(value: &TypeName, span: SourceSpan) -> TypeName {
    TypeName::builtin(
        "Result",
        vec![value.clone(), type_name("SerializationError", span)],
        None,
        span,
    )
}

fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "Result"
            | "Option"
            | "Box"
            | "Array"
            | "Buffer"
            | "Int"
            | "Bool"
            | "String"
            | "Usize"
            | "SerializationError"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
    )
}

fn expression_span(expression: &Expr) -> SourceSpan {
    match expression {
        Expr::Identifier { span, .. }
        | Expr::Integer { span, .. }
        | Expr::FieldAccess { span, .. }
        | Expr::Index { span, .. }
        | Expr::Call { span, .. }
        | Expr::DottedCall { span, .. }
        | Expr::Constructor { span, .. } => *span,
        _ => SourceSpan::new(0, 0),
    }
}

/// A parameter of a generated verb, which is dispatched statically.
pub(super) fn parameter(role: Role, name: &str, ty: TypeName, span: SourceSpan) -> Param {
    Param { role, name: name.to_owned(), dispatch: DispatchMode::Static, ty, span }
}

pub(super) fn storage_byte(index: u64, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Index {
        target: Box::new(Expr::FieldAccess {
            object: Box::new(identifier("value", span, ids)),
            field: "storage".to_owned(),
            resolved_type: None,
            span,
            id: ids.fresh(),
        }),
        index: Box::new(Expr::Integer {
            value: index.to_string(),
            suffix: None,
            span,
            id: ids.fresh(),
        }),
        span,
        id: ids.fresh(),
    }
}

pub(super) fn input_byte(index: u64, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Index {
        target: Box::new(identifier("input", span, ids)),
        index: Box::new(integer(index, None, span, ids)),
        span,
        id: ids.fresh(),
    }
}

pub(super) fn pack_zero_value(
    source_type: &str,
    source_identity: Option<&crate::ast::DeclarationIdentity>,
    capacity: u64,
    (span, storage_span): (SourceSpan, SourceSpan),
    ids: &mut NodeIds,
) -> Expr {
    Expr::StructLit {
        name: source_type.to_owned(),
        type_arguments: Vec::new(),
        resolved_type: Some(type_name_with_identity(source_type, source_identity, span)),
        fields: vec![StructFieldInit {
            name: "storage".to_owned(),
            value: Expr::Call {
                callee: format!("Array[u8,{capacity}]"),
                resolved_type: Some(TypeName::builtin(
                    "Array",
                    vec![
                        TypeName::builtin("u8", Vec::new(), None, span),
                        TypeName::constant(capacity.to_string(), capacity.to_string(), span),
                    ],
                    None,
                    span,
                )),
                generic_arguments: Vec::new(),
                arguments: Vec::new(),
                span: storage_span,
                id: ids.fresh(),
            },
            span,
        }],
        span,
        id: ids.fresh(),
    }
}

pub(super) fn result_ok(
    value_type: &TypeName,
    value: impl Into<Expr>,
    span: SourceSpan,
    ids: &mut NodeIds,
) -> Expr {
    result_constructor(value_type, "Ok", value.into(), span, ids)
}

pub(super) fn result_err(
    value_type: &TypeName,
    variant: &str,
    span: SourceSpan,
    ids: &mut NodeIds,
) -> Expr {
    result_constructor(
        value_type,
        "Err",
        Expr::Constructor {
            enum_type: TypeName::builtin("SerializationError", Vec::new(), None, span),
            variant: variant.to_owned(),
            arguments: Vec::new(),
            span,
            id: ids.fresh(),
        },
        span,
        ids,
    )
}

pub(super) fn short_result_constructor(
    method: &str,
    value: Expr,
    span: SourceSpan,
    ids: &mut NodeIds,
) -> Expr {
    Expr::Call {
        callee: method.to_owned(),
        resolved_type: None,
        generic_arguments: Vec::new(),
        arguments: vec![inferred_argument(value)],
        span,
        id: ids.fresh(),
    }
}

pub(super) fn result_constructor(
    value_type: &TypeName,
    method: &str,
    value: Expr,
    span: SourceSpan,
    ids: &mut NodeIds,
) -> Expr {
    Expr::Constructor {
        enum_type: crate::ast::TypeName::builtin(
            "Result",
            vec![value_type.clone(), type_name("SerializationError", span)],
            None,
            span,
        ),
        variant: method.to_owned(),
        arguments: vec![argument(None, Role::Erg, value)],
        span,
        id: ids.fresh(),
    }
}
