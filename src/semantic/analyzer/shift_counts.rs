//! The written count of a shift: a number of places from zero up to the width of the shifted type.

use crate::ast::{BinaryOp, Expr, UnaryOp};

use super::super::errors::{ConstantError, SemanticError, SemanticErrorKind};
use super::operator_validation::{
    integer_literal, integer_width, is_unsuffixed_integer_literal, parse_integer_magnitude,
};
use super::{Analyzer, expression_span};

impl Analyzer {
    /// An unsuffixed literal shift count must fit the shifted integer type; returns
    /// whether the count was such a literal, which makes the operands valid.
    pub(super) fn validate_literal_shift_count(
        &self,
        operator: BinaryOp,
        count: &Expr,
        shifted_type: &str,
    ) -> Result<bool, SemanticError> {
        let is_literal = matches!(operator, BinaryOp::ShiftLeft | BinaryOp::ShiftRight)
            && is_unsuffixed_integer_literal(count);
        if is_literal {
            self.validate_literal_fits(count, shifted_type)?;
        }
        Ok(is_literal)
    }

    /// Refuses a written count below zero, which is no count of any type: it is not asked whether
    /// the shifted type holds the number.
    /// REQ-TYPE-0088
    pub(super) fn reject_count_below_zero(
        &self,
        operator: BinaryOp,
        count: &Expr,
        shifted_type: &str,
    ) -> Result<(), SemanticError> {
        let below_zero = written_count(count).is_some_and(|number| number < 0);
        match constant_shift_error(operator, count, shifted_type) {
            Some(error) if below_zero && !self.accepted => Err(error),
            _ => Ok(()),
        }
    }
}

/// The fault of a written count that is no number of bits of the type `left_type`: it is below
/// zero, or not smaller than the width.
/// REQ-TYPE-0088
pub(super) fn constant_shift_error(
    operator: BinaryOp,
    right: &Expr,
    left_type: &str,
) -> Option<SemanticError> {
    if !matches!(operator, BinaryOp::ShiftLeft | BinaryOp::ShiftRight) {
        return None;
    }
    let number = written_count(right)?;
    let width = integer_width(left_type)?;
    let sign = if number < 0 { "-" } else { "" };
    let (literal, _) = integer_literal(right)?;
    (!(0..i128::from(width)).contains(&number)).then(|| SemanticError {
        kind: SemanticErrorKind::Constant(ConstantError::ShiftCountOutOfRange {
            count: format!("{sign}{literal}"),
            width,
        }),
        span: expression_span(right),
    })
}

/// The number that `count` writes, with at most one sign. An operator over a number, as in
/// `-(-1)`, is computed where it is reached.
fn written_count(count: &Expr) -> Option<i128> {
    match count {
        Expr::Integer { value, .. } => i128::try_from(parse_integer_magnitude(value)?).ok(),
        Expr::Grouping { expression, .. } | Expr::Cast { expression, .. } => {
            written_count(expression)
        }
        Expr::Unary { operator: UnaryOp::Negate, expression, .. } => {
            written_count(expression).filter(|number| *number >= 0)?.checked_neg()
        }
        _ => None,
    }
}
