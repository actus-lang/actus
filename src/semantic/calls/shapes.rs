use crate::ast::{Argument, Expr, PrimitiveType, primitive_type};
use crate::lexer::SourceSpan;

pub(in crate::semantic) fn argument_type_matches(
    expected: &str,
    found: &str,
    expression: &Expr,
) -> bool {
    let expected = strip_reference_role(expected);
    strip_reference_role(found) == expected || literal_takes_type(expected, expression)
}

/// True when `expression` is an integer literal that takes the integer type
/// `expected`: it has no suffix, or its suffix names that type (ADR-0119). The
/// range check stays with `validate_expected_literal`.
/// REQ-TYPE-0065: an operator over a literal, other than its sign, is no literal.
pub(in crate::semantic) fn integer_literal_takes_type(expected: &str, expression: &Expr) -> bool {
    matches!(primitive_type(expected), Some(PrimitiveType::Integer { .. }))
        && expression.integer_literal().is_some()
        && expression.integer_literal_suffix().is_none_or(|suffix| suffix == expected)
}

/// True when `expression` is a floating literal that takes the floating type `expected`: it has
/// no suffix, or its suffix names that type.
/// REQ-CG-0058
fn float_literal_takes_type(expected: &str, expression: &Expr) -> bool {
    let Expr::FloatLiteral { suffix, .. } = expression else { return false };
    matches!(primitive_type(expected), Some(PrimitiveType::Float { .. }))
        && suffix.as_deref().is_none_or(|suffix| suffix == expected)
}

/// True when `value` is an integer or a floating literal that takes the numeric type `expected`
/// of the place that receives it: a binding, or the value of an arm of a conditional.
/// REQ-TYPE-0056, REQ-TYPE-0064
pub(in crate::semantic) fn literal_takes_type(expected: &str, value: &Expr) -> bool {
    integer_literal_takes_type(expected, value) || float_literal_takes_type(expected, value)
}

fn strip_reference_role(type_name: &str) -> &str {
    type_name
        .strip_prefix("abs ")
        .or_else(|| type_name.strip_prefix("ins "))
        .or_else(|| type_name.strip_prefix("erg "))
        .or_else(|| type_name.strip_prefix("dat "))
        .unwrap_or(type_name)
}

pub(in crate::semantic) fn argument_span(argument: &Argument) -> SourceSpan {
    expression_span(&argument.expression)
}

pub(in crate::semantic) fn expression_span(expression: &Expr) -> SourceSpan {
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
