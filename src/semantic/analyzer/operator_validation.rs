use crate::ast::{
    BinaryOp, EnumPayload, Expr, HeldType, PrimitiveType, TypeName, UnaryOp, primitive_type,
};

use crate::lexer::SourceSpan;

use super::super::errors::{ConstantError, SemanticError, SemanticErrorKind};
use super::expressions::rules::{
    binary_operator_name, cast_literal_fits, cast_operand_literal, is_cast_integer_type,
    is_integer_type_name,
};
use super::shift_counts::constant_shift_error;
use super::{Analyzer, expression_span};
use crate::semantic::types::differing_names;

/// The left side of an operator, which was judged: what takes part there, and how it is written.
#[derive(Clone, Copy)]
pub(super) struct LeftOperand<'a> {
    /// The type of the participant; `None` when nothing is handed over.
    held: Option<HeldType>,
    /// The expression that stands there; `None` for the place of a compound assignment, which is
    /// read as the left side of its operator and is no literal.
    written: Option<&'a Expr>,
    span: SourceSpan,
}

impl LeftOperand<'_> {
    /// The place of a compound assignment, read by the operator in the statement at `span`.
    /// REQ-CG-0083
    pub(super) fn place(held: Option<HeldType>, span: SourceSpan) -> Self {
        Self { held, written: None, span }
    }
}

/// The `E1025` error for operands an operator cannot take. When the left operand is of a type the
/// operator never accepts (`f64 + f64`, `Bool < Bool`, `i32 && i32`) or the shift count is not
/// unsigned, it names what the operator accepts at the offending operand, so the message never
/// reads "expected `f64`, found `f64`". Otherwise it names the two differing operand types.
fn operand_type_error(
    operator: BinaryOp,
    left: SourceSpan,
    right: SourceSpan,
    (left_type, right_type): (&str, &str),
) -> SemanticError {
    let is_shift = matches!(operator, BinaryOp::ShiftLeft | BinaryOp::ShiftRight);
    let is_float = matches!(primitive_type(left_type), Some(PrimitiveType::Float { .. }));
    let left_integer = is_integer_type_name(left_type);
    let (expected, found, operand) = if is_shift && left_integer {
        ("unsigned integer", right_type, right)
    } else if (is_shift || operator.requires_same_operand_type()) && !left_integer {
        ("integer", left_type, left)
    } else if matches!(operator, BinaryOp::LogicalAnd | BinaryOp::LogicalOr) && left_type != "Bool"
    {
        ("Bool", left_type, left)
    } else if operator.is_relational() && !(left_integer || is_float) {
        ("integer or float", left_type, left)
    } else if matches!(operator, BinaryOp::Equals | BinaryOp::NotEquals) && left_type == right_type
    {
        ("integer, float, Bool or payload-free enum", left_type, left)
    } else {
        (left_type, right_type, right)
    };
    SemanticError {
        kind: SemanticErrorKind::TypeMismatch {
            callee: binary_operator_name(operator).to_owned(),
            parameter: "operands".to_owned(),
            expected: expected.to_owned(),
            found: found.to_owned(),
        },
        span: operand,
    }
}

impl Analyzer {
    /// `left` as the left side of an operator. REQ-CG-0079: it was judged before the operator.
    pub(super) fn judged_operand<'a>(&self, left: &'a Expr) -> LeftOperand<'a> {
        LeftOperand { held: self.lent_type(left), written: Some(left), span: expression_span(left) }
    }

    /// Judges `operator` by the types of its two sides, which were judged before it.
    /// REQ-CG-0079, REQ-TYPE-0077, REQ-TYPE-0085
    pub(super) fn validate_binary_operator(
        &self,
        operator: BinaryOp,
        left: LeftOperand<'_>,
        right: &Expr,
    ) -> Result<(), SemanticError> {
        let Some((left, second)) = self.judged_sides(operator, left, right) else {
            return Ok(());
        };
        let held = (left.held, second);
        let types = self.operand_names(held, left.span);
        let integers =
            held.0.zip(held.1).filter(|(left, right)| left.is_integer() && right.is_integer());
        // Comparisons of two integers follow the arithmetic rule (ADR-0120).
        if operator.requires_same_operand_type() || operator.is_comparison() && integers.is_some() {
            return self.validate_same_type_operands(operator, left, right, integers, &types);
        }
        let shifted = held.0.is_some_and(HeldType::is_integer);
        if shifted {
            left.written.map_or(Ok(()), |left| self.validate_shifted_literal(left))?;
            self.reject_count_below_zero(operator, right, &types.0)?;
        }
        if (shifted && self.validate_literal_shift_count(operator, right, &types.0)?)
            || held.0.zip(held.1).is_some_and(|held| self.operand_types_match(operator, held))
        {
            return self.validate_constant_operator(operator, left.written, right, &types.0);
        }
        let right = expression_span(right);
        Err(operand_type_error(operator, left.span, right, (&types.0, &types.1)))
    }

    /// Judges the number that a shift moves. The count has a type of its own and says nothing about
    /// the number, so a literal without a suffix is what the place takes and otherwise an `Int`.
    /// REQ-TYPE-0103
    fn validate_shifted_literal(&self, shifted: &Expr) -> Result<(), SemanticError> {
        match shifted.is_plain_integer_literal() {
            true => self.validate_literal_without_type(shifted),
            false => Ok(()),
        }
    }

    /// Rejects a comparison whose right side handed over the participant that its left side
    /// observes: `operator` reads both when it acts. A scalar was read where it was written.
    /// REQ-OWN-0131
    pub(super) fn ensure_operand_held(
        &self,
        operator: BinaryOp,
        left: &Expr,
    ) -> Result<(), SemanticError> {
        let place = left.ungrouped();
        let gone = !self.gives_value(place)
            && match self.root_binding_index(place) {
                Some(_) => !self.is_readable_owner(place),
                None => self.lender_that_left(place).is_some(),
            };
        if !gone {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::invalid_argument_role(
                binary_operator_name(operator),
                "left operand",
            ),
            span: expression_span(left),
        })
    }

    /// The two sides that `operator` judges. Where control leaves an operand on every path no value
    /// arrives there, so a value that the operator takes beside the other operand stands in for it,
    /// unless the place around the operator names the type of the number. `None` where both leave
    /// and nothing names a type: there is nothing to judge.
    /// REQ-TYPE-0077
    fn judged_sides<'a>(
        &self,
        operator: BinaryOp,
        left: LeftOperand<'a>,
        right: &Expr,
    ) -> Option<(LeftOperand<'a>, Option<HeldType>)> {
        let absent =
            (left.written.is_some_and(Expr::leaves_without_a_type), right.leaves_without_a_type());
        let shifts = matches!(operator, BinaryOp::ShiftLeft | BinaryOp::ShiftRight);
        let same = operator.requires_same_operand_type();
        let first = left.held.filter(|_| !absent.0 || shifts || same);
        let second = self.lent_type(right).filter(|_| !absent.1 || same);
        let number =
            |name: &str| HeldType::of(&TypeName::builtin(name, Vec::new(), None, left.span)).ok();
        let (first, second) = match (first, second) {
            (None, None) if absent == (true, true) => return None,
            (first, None) if absent.1 && shifts => (first, number("Usize")),
            (first, None) if absent.1 => (first, first),
            (None, second) if absent.0 && shifts => (number("Int"), second),
            (None, second) if absent.0 => (second, second),
            sides => sides,
        };
        let span = if absent.0 { expression_span(right) } else { left.span };
        Some((LeftOperand { held: first, span, ..left }, second))
    }

    /// Whether a comparison that is not of two integers, a logical operator or a shift takes
    /// participants of the types `left` and `right`. A type is compared by its declaration. An
    /// operator observes both sides, so it is not asked who holds them.
    /// REQ-TYPE-0081, REQ-VIEW-0125
    fn operand_types_match(&self, operator: BinaryOp, (left, right): (HeldType, HeldType)) -> bool {
        match operator {
            BinaryOp::LogicalAnd | BinaryOp::LogicalOr => left.is_bool() && right.is_bool(),
            BinaryOp::Equals | BinaryOp::NotEquals => {
                left.same_type(right)
                    && (left.is_float() || left.is_bool() || self.is_payload_free_enum(left))
            }
            operator if operator.is_relational() => left == right && left.is_float(),
            // Only shifts remain: any integer value, an unsigned count.
            _ => left.is_integer() && right.is_unsigned_integer(),
        }
    }

    pub(in crate::semantic) fn is_payload_free_enum(&self, held: HeldType) -> bool {
        let type_name = self.spelled(held, SourceSpan::new(0, 0));
        self.named_enum(&type_name).is_some_and(|definition| {
            definition.variants.iter().all(|variant| matches!(variant.payload, EnumPayload::Unit))
        })
    }

    /// How a message names the types of two operands: a type parameter with the name of the other
    /// type is named with its declaration.
    /// REQ-TYPE-0081
    fn operand_names(
        &self,
        (left, right): (Option<HeldType>, Option<HeldType>),
        span: SourceSpan,
    ) -> (String, String) {
        match left.zip(right).filter(|(left, right)| !left.same_type(*right)) {
            Some((left, right)) => {
                differing_names(&self.spelled(left, span), &self.spelled(right, span))
            }
            None => (self.held_name(left, span), self.held_name(right, span)),
        }
    }

    /// Both operands of an arithmetic or bitwise operator have one integer
    /// type. An unsuffixed literal on either side takes the other side's type
    /// and must fit it; any other difference is `E1140` (ADR-0119).
    fn validate_same_type_operands(
        &self,
        operator: BinaryOp,
        left: LeftOperand<'_>,
        right: &Expr,
        integers: Option<(HeldType, HeldType)>,
        (left_type, right_type): &(String, String),
    ) -> Result<(), SemanticError> {
        let Some((left_integer, right_integer)) = integers else {
            let right = expression_span(right);
            return Err(operand_type_error(operator, left.span, right, (left_type, right_type)));
        };
        let left_literal = left.written.filter(|left| left.is_plain_integer_literal());
        let mut operand_type = left_type;
        if right.is_plain_integer_literal() {
            self.validate_literal_fits(right, left_type)?;
            if let Some(left) = left_literal {
                self.validate_literal_fits(left, left_type)?;
            }
        } else if let Some(left) = left_literal {
            self.validate_literal_fits(left, right_type)?;
            operand_type = right_type;
        } else if !left_integer.same_type(right_integer) {
            return Err(SemanticError {
                kind: SemanticErrorKind::MixedIntegerOperands {
                    operator: operator.symbol().to_owned(),
                    left: left_type.to_owned(),
                    right: right_type.to_owned(),
                },
                span: expression_span(right),
            });
        }
        self.validate_constant_operator(operator, left.written, right, operand_type)
    }

    pub(super) fn validate_literal_fits(
        &self,
        literal: &Expr,
        type_name: &str,
    ) -> Result<(), SemanticError> {
        let expected =
            TypeName::builtin(type_name.to_owned(), Vec::new(), None, expression_span(literal));
        self.validate_expected_literal(literal, &expected)
    }

    /// Rejects an operator whose written operands show that it cannot give its result.
    /// REQ-CG-0066: a program that was accepted is not judged again by the numbers it is made of.
    fn validate_constant_operator(
        &self,
        operator: BinaryOp,
        left: Option<&Expr>,
        right: &Expr,
        left_type: &str,
    ) -> Result<(), SemanticError> {
        if self.accepted {
            return Ok(());
        }
        let overflow =
            left.and_then(|left| constant_overflow_error(operator, left, right, left_type));
        if let Some(error) = overflow {
            return Err(error);
        }
        if matches!(operator, BinaryOp::Remainder) && is_zero_integer(right) {
            return Err(SemanticError {
                kind: SemanticErrorKind::Constant(ConstantError::RemainderByZero),
                span: expression_span(right),
            });
        }
        if let Some(error) = constant_shift_error(operator, right, left_type) {
            return Err(error);
        }
        Ok(())
    }

    /// A cast is between integer types, and a written literal fits the target.
    /// REQ-CG-0066: the operand that an instance is made of is judged where the cast is reached.
    pub(super) fn validate_primitive_cast(
        &self,
        expression: &Expr,
        target: &TypeName,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let source = self.type_of(expression);
        if !source.is_some_and(HeldType::is_integer) || !is_cast_integer_type(&target.name) {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidPrimitiveCast {
                    source: self.found_name(expression),
                    target: target.name.clone(),
                },
                span,
            });
        }
        if !self.accepted
            && let Some((literal, negative)) = cast_operand_literal(expression)
            && !cast_literal_fits(&literal, negative, &target.name)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::PrimitiveCastOutOfRange {
                    target: target.name.clone(),
                    literal: if negative { format!("-{literal}") } else { literal },
                },
                span: expression_span(expression),
            });
        }
        // A number without a suffix has the type of the cast, and so has every sign before it.
        let sign_fault = (!self.accepted && expression.is_plain_integer_literal())
            .then(|| constant_sign_error(expression, &target.name));
        sign_fault.flatten().map_or(Ok(()), Err)
    }
}

pub(super) fn is_unsuffixed_integer_literal(expression: &Expr) -> bool {
    match expression {
        Expr::Integer { suffix: None, .. } => true,
        Expr::Grouping { expression, .. } | Expr::Cast { expression, .. } => {
            is_unsuffixed_integer_literal(expression)
        }
        Expr::Unary { operator: UnaryOp::Negate, expression, .. } => {
            is_unsuffixed_integer_literal(expression)
        }
        _ => false,
    }
}

/// A trapping `+`, `-`, `*` or `/` whose operands are integer literals and
/// whose result does not fit the operand type (ADR-0115). Only `MIN / -1`
/// overflows a division; a remainder never does (`MIN % -1` is 0).
fn constant_overflow_error(
    operator: BinaryOp,
    left: &Expr,
    right: &Expr,
    left_type: &str,
) -> Option<SemanticError> {
    if !matches!(
        operator,
        BinaryOp::Add | BinaryOp::Subtract | BinaryOp::Multiply | BinaryOp::Divide
    ) {
        return None;
    }
    let value = literal_operation_value(operator, left, right)?;
    let span = SourceSpan::new(expression_span(left).start, expression_span(right).end);
    overflow_error(value, operator, left_type, span)
}

/// The fault of a sign in `expression`, a value of the integer type `type_name`: `-x` is judged as
/// `0 - x` is. The innermost fault is the one reported.
/// REQ-CG-0077
pub(in crate::semantic) fn constant_sign_error(
    expression: &Expr,
    type_name: &str,
) -> Option<SemanticError> {
    let (operand, span) = match expression {
        Expr::Grouping { expression, .. } => return constant_sign_error(expression, type_name),
        Expr::Unary { operator: UnaryOp::Negate, expression, span, .. } => (expression, *span),
        _ => return None,
    };
    constant_sign_error(operand, type_name).or_else(|| {
        let value = literal_arithmetic_value(operand)?.checked_neg()?;
        overflow_error(value, BinaryOp::Subtract, type_name, span)
    })
}

/// The fault of an operation whose result `value` does not fit the integer type `type_name`.
fn overflow_error(
    value: i128,
    operator: BinaryOp,
    type_name: &str,
    span: SourceSpan,
) -> Option<SemanticError> {
    let (minimum, maximum) = integer_range(type_name)?;
    (value < minimum || value > maximum).then(|| SemanticError {
        kind: SemanticErrorKind::Constant(ConstantError::ArithmeticOverflow {
            operator: operator.symbol().to_owned(),
            ty: type_name.to_owned(),
        }),
        span,
    })
}

/// The exact value of an expression built from integer literals with `+`,
/// `-`, `*`, `/` and negation, or `None` when an operand is not a literal.
fn literal_arithmetic_value(expression: &Expr) -> Option<i128> {
    match expression {
        Expr::Integer { value, .. } => i128::try_from(parse_integer_magnitude(value)?).ok(),
        Expr::Grouping { expression, .. } => literal_arithmetic_value(expression),
        Expr::Unary { operator: UnaryOp::Negate, expression, .. } => {
            literal_arithmetic_value(expression)?.checked_neg()
        }
        Expr::Binary { left, operator, right, .. } => {
            literal_operation_value(*operator, left, right)
        }
        _ => None,
    }
}

/// [`literal_arithmetic_value`] of `left operator right`.
fn literal_operation_value(operator: BinaryOp, left: &Expr, right: &Expr) -> Option<i128> {
    let left = literal_arithmetic_value(left)?;
    let right = literal_arithmetic_value(right)?;
    match operator {
        BinaryOp::Add => left.checked_add(right),
        BinaryOp::Subtract => left.checked_sub(right),
        BinaryOp::Multiply => left.checked_mul(right),
        BinaryOp::Divide => left.checked_div(right),
        _ => None,
    }
}

fn integer_range(name: &str) -> Option<(i128, i128)> {
    let signed = name == "Int"
        || matches!(primitive_type(name), Some(PrimitiveType::Integer { signed: true, .. }));
    let width = u32::from(integer_width(name)?);
    if width >= 128 {
        return signed.then_some((i128::MIN, i128::MAX)).or(Some((0, i128::MAX)));
    }
    Some(if signed {
        (-(1i128 << (width - 1)), (1i128 << (width - 1)) - 1)
    } else {
        (0, (1i128 << width) - 1)
    })
}

fn is_zero_integer(expression: &Expr) -> bool {
    integer_literal(expression).is_some_and(|(literal, negative)| {
        !negative && parse_integer_magnitude(&literal) == Some(0)
    })
}

pub(super) fn integer_width(name: &str) -> Option<u16> {
    if name == "Int" {
        return Some(32);
    }
    match primitive_type(name) {
        Some(PrimitiveType::Integer { width, .. }) => Some(u16::from(width)),
        _ => None,
    }
}

pub(super) fn integer_literal(expression: &Expr) -> Option<(String, bool)> {
    match expression {
        Expr::Integer { value, .. } => Some((value.clone(), false)),
        Expr::Grouping { expression, .. } => integer_literal(expression),
        Expr::Unary { operator: UnaryOp::Negate, expression, .. } => {
            let (value, _) = integer_literal(expression)?;
            Some((value, true))
        }
        Expr::Cast { expression, .. } => integer_literal(expression),
        _ => None,
    }
}

pub(super) fn parse_integer_magnitude(literal: &str) -> Option<u128> {
    literal
        .strip_prefix("0x")
        .or_else(|| literal.strip_prefix("0X"))
        .map_or_else(|| literal.parse().ok(), |digits| u128::from_str_radix(digits, 16).ok())
}
