use crate::ast::{Expr, PrimitiveType, TypeName, primitive_type};

use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    pub(crate) fn validate_typed_float_literal(
        &self,
        value: &str,
        suffix: Option<&str>,
        span: crate::lexer::SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(suffix) = suffix else { return Ok(()) };
        if !matches!(suffix, "f32" | "f64") || value.parse::<f64>().is_err() {
            return Err(SemanticError {
                kind: SemanticErrorKind::NumericLiteralOutOfRange {
                    ty: suffix.to_owned(),
                    literal: value.to_owned(),
                },
                span,
            });
        }
        Ok(())
    }

    pub(crate) fn validate_typed_integer_literal(
        &self,
        value: &str,
        suffix: Option<&str>,
        span: crate::lexer::SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(suffix) = suffix else { return Ok(()) };
        let expected = TypeName::builtin(suffix, Vec::new(), None, span);
        let expression =
            Expr::Integer { value: value.to_owned(), suffix: Some(suffix.to_owned()), span };
        if primitive_type(suffix).is_none() {
            return Err(SemanticError {
                kind: SemanticErrorKind::NumericLiteralOutOfRange {
                    ty: suffix.to_owned(),
                    literal: value.to_owned(),
                },
                span,
            });
        }
        self.validate_expected_literal(&expression, &expected)
    }

    pub(crate) fn validate_typed_integer_expression(
        &self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let Some(suffix) = integer_literal_suffix(expression) else { return Ok(()) };
        let span = crate::semantic::analyzer::expression_span(expression);
        let expected = TypeName::builtin(suffix, Vec::new(), None, span);
        self.validate_expected_literal(expression, &expected)
    }

    /// Visits the operand of a unary operator. `-N` is one value: the literal alone may be out
    /// of range (`128i8`) while `-N` fits, so a typed integer literal under `-` is not checked
    /// by itself; the whole negated literal is checked afterwards.
    pub(crate) fn visit_unary_operand(
        &mut self,
        operator: crate::ast::UnaryOp,
        operand: &Expr,
    ) -> Result<(), SemanticError> {
        if let (crate::ast::UnaryOp::Negate, Expr::Integer { value, suffix, span }) =
            (operator, operand)
            && suffix.as_deref().is_some_and(|name| {
                matches!(primitive_type(name), Some(PrimitiveType::Integer { .. }))
            })
        {
            self.record_literal_fact("integer", value, suffix, *span);
            return Ok(());
        }
        self.visit_consumed_expression(operand)
    }

    /// A `Buffer` length is an `Int`. A suffixed integer literal (`4u8`) is not an `Int`, so it
    /// is not a valid length whatever its value, as an owner of the same type is not.
    pub(crate) fn is_suffixed_integer_literal(&self, expression: &Expr) -> bool {
        integer_literal_suffix(expression).is_some()
    }

    /// An unsuffixed integer literal with no expected type is an `Int`; reject values outside it.
    pub(crate) fn validate_default_integer_literal(
        &self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if integer_literal_suffix(expression).is_some() {
            return Ok(());
        }
        let span = crate::semantic::analyzer::expression_span(expression);
        self.validate_expected_literal(
            expression,
            &TypeName::builtin("Int", Vec::new(), None, span),
        )
    }

    pub(crate) fn validate_expected_literal(
        &self,
        expression: &Expr,
        expected: &TypeName,
    ) -> Result<(), SemanticError> {
        // `Int` is not a primitive name but has the range of `i32`; it is checked under its own name.
        let integer = if expected.name == "Int" {
            Some(PrimitiveType::Integer { signed: true, width: 32 })
        } else {
            primitive_type(&expected.name)
        };
        let Some(PrimitiveType::Integer { signed, width }) = integer else { return Ok(()) };
        let Some((literal, negative)) = integer_literal(expression) else { return Ok(()) };
        let magnitude = parse_integer_magnitude(&literal).ok_or_else(|| SemanticError {
            kind: SemanticErrorKind::NumericLiteralOutOfRange {
                ty: expected.name.clone(),
                literal: format_literal(&literal, negative),
            },
            span: super::super::analyzer::expression_span(expression),
        })?;
        let valid = if signed {
            signed_literal_fits(magnitude, negative, width)
        } else {
            !negative && magnitude <= unsigned_maximum(width)
        };
        if valid {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::NumericLiteralOutOfRange {
                ty: expected.name.clone(),
                literal: format_literal(&literal, negative),
            },
            span: super::super::analyzer::expression_span(expression),
        })
    }
}

fn integer_literal_suffix(expression: &Expr) -> Option<&str> {
    match expression {
        Expr::Integer { suffix, .. } => suffix.as_deref(),
        Expr::Grouping { expression, .. } | Expr::Unary { expression, .. } => {
            integer_literal_suffix(expression)
        }
        _ => None,
    }
}

fn integer_literal(expression: &Expr) -> Option<(String, bool)> {
    match expression {
        Expr::Integer { value, .. } => Some((value.clone(), false)),
        Expr::Grouping { expression, .. } => integer_literal(expression),
        Expr::Unary { operator: crate::ast::UnaryOp::Negate, expression, .. } => {
            let (value, _) = integer_literal(expression)?;
            Some((value, true))
        }
        _ => None,
    }
}

fn parse_integer_magnitude(literal: &str) -> Option<u128> {
    literal
        .strip_prefix("0x")
        .or_else(|| literal.strip_prefix("0X"))
        .map_or_else(|| literal.parse().ok(), |digits| u128::from_str_radix(digits, 16).ok())
}

fn unsigned_maximum(width: u8) -> u128 {
    if width == 128 { u128::MAX } else { (1_u128 << width) - 1 }
}

fn signed_literal_fits(magnitude: u128, negative: bool, width: u8) -> bool {
    if width == 128 {
        return if negative { magnitude <= 1_u128 << 127 } else { magnitude <= i128::MAX as u128 };
    }
    let positive_maximum = (1_u128 << (width - 1)) - 1;
    let negative_maximum = 1_u128 << (width - 1);
    if negative { magnitude <= negative_maximum } else { magnitude <= positive_maximum }
}

fn format_literal(literal: &str, negative: bool) -> String {
    if negative { format!("-{literal}") } else { literal.to_owned() }
}
