use crate::ast::{Argument, EnumDef, EnumVariant, Expr, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::errors::{SemanticError, SemanticErrorKind};

pub(super) fn strip_reference_role(type_name: &str) -> String {
    type_name
        .strip_prefix("abs ")
        .or_else(|| type_name.strip_prefix("ins "))
        .or_else(|| type_name.strip_prefix("erg "))
        .or_else(|| type_name.strip_prefix("dat "))
        .unwrap_or(type_name)
        .to_owned()
}

pub(super) fn named_argument_error(
    enum_name: &str,
    variant: &str,
    name: &str,
    argument: &Argument,
) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::EnumVariantArgumentName {
            enum_name: enum_name.to_owned(),
            variant: variant.to_owned(),
            name: name.to_owned(),
        },
        span: argument_span(argument),
    }
}

pub(super) fn find_variant<'a>(definition: &'a EnumDef, name: &str) -> Option<&'a EnumVariant> {
    definition.variants.iter().find(|variant| variant.name == name)
}

pub(super) fn unknown_variant(enum_name: &str, variant: &str, span: SourceSpan) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::UnknownEnumVariant {
            enum_name: enum_name.to_owned(),
            variant: variant.to_owned(),
        },
        span,
    }
}

pub(super) fn argument_count(
    enum_name: &str,
    variant: &str,
    expected: usize,
    found: usize,
    span: SourceSpan,
) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::EnumVariantArgumentCount {
            enum_name: enum_name.to_owned(),
            variant: variant.to_owned(),
            expected,
            found,
        },
        span,
    }
}

/// REQ-TYPE-0071: the fault of a variant with a payload that is written without parentheses
/// although none of its slots takes an argument.
pub(super) fn without_parentheses(
    enum_type: &TypeName,
    variant: &str,
    span: SourceSpan,
) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::EnumVariantWithoutParentheses {
            enum_type: enum_type.spelling(),
            variant: variant.to_owned(),
        },
        span,
    }
}

/// The fault of an argument without a name, written for a variant that declares named fields.
pub(super) fn unnamed_argument(
    enum_name: &str,
    variant: &str,
    argument: &Argument,
) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::EnumVariantArgumentUnnamed {
            enum_name: enum_name.to_owned(),
            variant: variant.to_owned(),
        },
        span: argument_span(argument),
    }
}

/// REQ-TYPE-0057, REQ-DIAG-0031: the fault of an argument written for the payload slot `slot`
/// of the type `Void` (E1141).
pub(super) fn void_slot_argument(
    enum_name: &str,
    variant: &str,
    slot: &str,
    argument: &Argument,
) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::VoidPlace(crate::semantic::VoidPlaceFault::SlotArgument {
            constructor: format!("{enum_name}.{variant}"),
            slot: slot.to_owned(),
        }),
        span: argument_span(argument),
    }
}

pub(super) fn argument_span(argument: &Argument) -> SourceSpan {
    match &argument.expression {
        Expr::Identifier { span, .. }
        | Expr::Integer { span, .. }
        | Expr::BoolLiteral { span, .. }
        | Expr::BufferLiteral { span, .. }
        | Expr::FloatLiteral { span, .. }
        | Expr::StringLiteral { span, .. }
        | Expr::Grouping { span, .. }
        | Expr::Unary { span, .. }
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
        | Expr::If { span, .. }
        | Expr::Cast { span, .. } => *span,
    }
}
