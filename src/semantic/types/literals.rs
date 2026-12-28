use crate::ast::{Expr, HeldType, PrimitiveType, TypeName, primitive_type};

use super::super::analyzer::{Analyzer, constant_sign_error, is_integer_type_name};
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

    /// Checks that `literal`, an integer literal, fits the type its suffix names.
    pub(crate) fn validate_typed_integer_literal(
        &self,
        literal: &Expr,
    ) -> Result<(), SemanticError> {
        let Expr::Integer { value, suffix: Some(suffix), span, .. } = literal else {
            return Ok(());
        };
        if !is_integer_type_name(suffix) {
            return Err(SemanticError {
                kind: SemanticErrorKind::NumericLiteralOutOfRange {
                    ty: suffix.clone(),
                    literal: value.clone(),
                },
                span: *span,
            });
        }
        let expected = TypeName::builtin(suffix, Vec::new(), None, *span);
        self.validate_expected_literal(literal, &expected)
    }

    /// Judges the unary expression `expression` by the numbers that it is made of. A literal with
    /// a suffix fits the type of the suffix, and one without is judged by the place that gives it
    /// a type. The sign before any other value is an action on it, and its result has to fit the
    /// type of the value (REQ-CG-0077).
    pub(crate) fn validate_unary_numbers(&self, expression: &Expr) -> Result<(), SemanticError> {
        if expression.integer_literal().is_none() {
            let held = self.type_of(expression).filter(|_| !self.accepted);
            let number = held.and_then(HeldType::language_name);
            let fault = number.and_then(|name| constant_sign_error(expression, name));
            return fault.map_or(Ok(()), Err);
        }
        let Some(suffix) = expression.integer_literal_suffix() else { return Ok(()) };
        let span = crate::semantic::analyzer::expression_span(expression);
        let expected = TypeName::builtin(suffix, Vec::new(), None, span);
        self.validate_expected_literal(expression, &expected)
    }

    /// Visits the operand of a unary operator. `-N` is one value: the literal alone may be out
    /// of range (`128i8`) while `-N` fits, so a typed integer literal under `-` is not checked
    /// by itself; the whole negated literal is checked afterwards.
    /// `~` and `-%` give their operand no type, and `-%2147483648` writes the smallest `Int`.
    /// REQ-TYPE-0100, REQ-TYPE-0102
    /// REQ-CG-0050: a suffixed literal under `-` is judged here and gets its record here.
    pub(crate) fn visit_unary_operand(
        &mut self,
        operator: crate::ast::UnaryOp,
        operand: &Expr,
    ) -> Result<(), SemanticError> {
        if let (crate::ast::UnaryOp::Negate, Expr::Integer { suffix, .. }) = (operator, operand)
            && suffix.as_deref().is_some_and(is_integer_type_name)
        {
            self.record_literal_fact(operand);
            // The literal is judged here, as a part of `-N`, and gets its record.
            self.settle(operand);
            return Ok(());
        }
        self.visit_operand_of_one_type(operand)?;
        match operator {
            crate::ast::UnaryOp::WrappingNegate if is_smallest_int_unsigned(operand) => Ok(()),
            crate::ast::UnaryOp::BitwiseNot | crate::ast::UnaryOp::WrappingNegate => {
                self.validate_literal_without_type(operand)
            }
            _ => Ok(()),
        }
    }

    /// An unsuffixed integer literal with no expected type is an `Int`; reject values outside it.
    /// REQ-CG-0055: the check says that the literal fits an `Int` and makes no record: the place
    /// may still give the literal a type, as the `if` or `case` whose arm it ends does.
    pub(crate) fn validate_default_integer_literal(
        &self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if expression.integer_literal_suffix().is_some() {
            return Ok(());
        }
        let span = crate::semantic::analyzer::expression_span(expression);
        self.written_literal_fits(expression, &TypeName::builtin("Int", Vec::new(), None, span))
    }

    /// Judges the literal `taken` that a `ref` observes or that a `~` or a `-%` acts on: none of them
    /// gives it a type, so a literal without a suffix is an `Int` there. A place that expects another
    /// type of the whole expression compares the two types and reports that.
    /// REQ-TYPE-0097, REQ-TYPE-0100, REQ-TYPE-0102
    pub(crate) fn validate_literal_without_type(&self, taken: &Expr) -> Result<(), SemanticError> {
        match &self.expected_expression_type {
            Some(expected) if expected.name != "Int" => Ok(()),
            _ => self.validate_default_integer_literal(taken),
        }
    }

    /// Checks that the integer literal `expression` fits the integer type `expected`, which the
    /// place that receives it gives it. A floating literal fits every floating type
    /// (REQ-CG-0058).
    /// REQ-CG-0062: a literal whose suffix names another type takes nothing from the place: the
    /// place compares its own type with the type of the suffix, and that comparison reports it.
    pub(crate) fn validate_expected_literal(
        &self,
        expression: &Expr,
        expected: &TypeName,
    ) -> Result<(), SemanticError> {
        if expression.integer_literal_suffix().is_some_and(|suffix| suffix != expected.name) {
            return Ok(());
        }
        self.validate_literal_range(expression, expected)
    }

    /// [`literal_fits`] for a literal that the author wrote. A program that was accepted has been
    /// through it, and the number that an instance has for a const generic parameter is no
    /// literal of the program.
    /// REQ-CG-0066
    fn written_literal_fits(
        &self,
        expression: &Expr,
        expected: &TypeName,
    ) -> Result<(), SemanticError> {
        if self.accepted { Ok(()) } else { literal_fits(expression, expected) }
    }

    /// Checks that the integer literal `expression` fits `expected`, whatever suffix it has.
    /// REQ-CG-0055: the action that receives an unsuffixed literal checks it here against the
    /// type it takes, and this makes the record of the literal.
    pub(crate) fn validate_literal_range(
        &self,
        expression: &Expr,
        expected: &TypeName,
    ) -> Result<(), SemanticError> {
        self.written_literal_fits(expression, expected)?;
        let takes_type = if expression.is_plain_float_literal() {
            matches!(primitive_type(&expected.name), Some(PrimitiveType::Float { .. }))
        } else {
            literal_range(expected).is_some()
        };
        if takes_type {
            self.settle_literal(expression, Some(expected));
        }
        Ok(())
    }
}

/// The sign and the width of the integer type `expected`; `None` for any other type.
fn literal_range(expected: &TypeName) -> Option<(bool, u8)> {
    // `Int` is not a primitive name but has the range of `i32`; it is checked under its own name.
    let integer = if expected.name == "Int" {
        Some(PrimitiveType::Integer { signed: true, width: 32 })
    } else {
        primitive_type(&expected.name)
    };
    match integer {
        Some(PrimitiveType::Integer { signed, width }) => Some((signed, width)),
        _ => None,
    }
}

/// Whether the integer literal `expression` fits the integer type `expected`; any other
/// expression and any other type are accepted. One sign is a part of the literal, and each sign
/// before that one is an action that has a result in the type (REQ-CG-0077).
fn literal_fits(expression: &Expr, expected: &TypeName) -> Result<(), SemanticError> {
    let Some((signed, width)) = literal_range(expected) else { return Ok(()) };
    let Some((literal, negative)) = integer_literal(expression) else { return Ok(()) };
    let out_of_range = || SemanticError {
        kind: SemanticErrorKind::NumericLiteralOutOfRange {
            ty: expected.name.clone(),
            literal: format_literal(&literal, negative),
        },
        span: super::super::analyzer::expression_span(expression),
    };
    let magnitude = parse_integer_magnitude(&literal).ok_or_else(out_of_range)?;
    let valid = if signed {
        signed_literal_fits(magnitude, negative, width)
    } else {
        !negative && magnitude <= unsigned_maximum(width)
    };
    if !valid {
        return Err(out_of_range());
    }
    constant_sign_error(expression, &expected.name).map_or(Ok(()), Err)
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

/// Whether `operand` is the literal 2147483648 without a sign, which no `Int` holds and whose
/// negation is the smallest `Int`.
/// REQ-TYPE-0102
fn is_smallest_int_unsigned(operand: &Expr) -> bool {
    integer_literal(operand).is_some_and(|(literal, negative)| {
        !negative && parse_integer_magnitude(&literal) == Some(1 << 31)
    })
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
