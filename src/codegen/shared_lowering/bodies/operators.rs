//! The operators of scalars: an operation that has no number for its operands stops the program.

use crate::ast::{BinaryOp, TypeId, UnaryOp};
use crate::codegen::contract::LiteralNumber;
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendIntegerBinaryOp, BackendIntegerCompareOp,
    BackendIntegerUnaryOp, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::{Constant, Operand};

use super::super::errors::unsupported;
use super::blocks::BodyLowering;

/// What stops the program before `operation` on operands of the type `ty`: division and remainder
/// by zero, a signed division of the smallest number by `-1`, and a shift by the width of the
/// type or more.
pub(in crate::codegen::shared_lowering) fn push_operation_traps(
    operation: BackendIntegerBinaryOp,
    (left, right): (BackendValueId, BackendValueId),
    ty: BackendValueType,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) {
    use BackendIntegerBinaryOp::{Divide, Remainder, ShiftLeft, ShiftRight};
    let BackendValueType::Integer { signed, width } = ty else { return };
    if matches!(operation, Divide | Remainder) {
        instructions.push(BackendInstruction::TrapIfZero {
            value: right,
            reason: "integer division or remainder by zero".to_owned(),
            span,
        });
    }
    // Only a signed division overflows (`MIN / -1`); an unsigned divisor with all bits set is an
    // ordinary value.
    if operation == Divide && signed {
        instructions.push(BackendInstruction::TrapIfSignedDivisionOverflow {
            left,
            right,
            width,
            reason: "signed integer division overflow".to_owned(),
            span,
        });
    }
    if matches!(operation, ShiftLeft | ShiftRight) {
        instructions.push(BackendInstruction::TrapIfShiftCountOutOfRange {
            count: right,
            width,
            reason: "integer shift count exceeds operand width".to_owned(),
            span,
        });
    }
}

impl BodyLowering<'_> {
    pub(super) fn unary(
        &mut self,
        operator: UnaryOp,
        operand: &Operand,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let operand = self.operand(operand, span)?;
        let ty = self.values.ty(operand);
        let operation = match (operator, ty) {
            (UnaryOp::Negate, BackendValueType::Float { .. }) => {
                let negate = |result| BackendInstruction::FloatNegate { result, operand, ty, span };
                return Ok(self.made(ty, negate));
            }
            (UnaryOp::Negate, BackendValueType::Integer { .. }) => {
                BackendIntegerUnaryOp::TrappingNegate
            }
            (UnaryOp::WrappingNegate, BackendValueType::Integer { .. }) => {
                BackendIntegerUnaryOp::Negate
            }
            (UnaryOp::BitwiseNot, BackendValueType::Integer { .. }) => {
                BackendIntegerUnaryOp::BitwiseNot
            }
            (UnaryOp::LogicalNot, BackendValueType::Bool) => BackendIntegerUnaryOp::LogicalNot,
            _ => return Err(unsupported(span, "internal error: an operator without its operand")),
        };
        Ok(self.made(ty, |result| BackendInstruction::IntegerUnary {
            result,
            operation,
            operand,
            ty,
            span,
        }))
    }

    pub(super) fn binary(
        &mut self,
        operator: BinaryOp,
        (left, right): (&Operand, &Operand),
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let (left, right) = (self.operand(left, span)?, self.operand(right, span)?);
        let ty = self.values.ty(left);
        // The count of a shift has a type of its own.
        let is_shift = matches!(operator, BinaryOp::ShiftLeft | BinaryOp::ShiftRight);
        if !is_shift && self.values.ty(right) != ty {
            return Err(unsupported(span, "internal error: the operands have two types"));
        }
        let Some(operation) = BackendIntegerBinaryOp::from_source(operator) else {
            return self.comparison(operator, (left, right), ty, span);
        };
        if !matches!(ty, BackendValueType::Integer { .. }) {
            return Err(unsupported(span, "internal error: an operator without its operand"));
        }
        push_operation_traps(operation, (left, right), ty, span, &mut self.instructions);
        Ok(self.made(ty, |result| BackendInstruction::IntegerBinary {
            result,
            operation,
            left,
            right,
            ty,
            span,
        }))
    }

    fn comparison(
        &mut self,
        operator: BinaryOp,
        (left, right): (BackendValueId, BackendValueId),
        ty: BackendValueType,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let operation = BackendIntegerCompareOp::from_source(operator)
            .ok_or_else(|| unsupported(span, "internal error: a branch is no operator"))?;
        let signed = match ty {
            BackendValueType::Float { .. } => {
                return Ok(self.made(BackendValueType::Bool, |result| {
                    BackendInstruction::FloatCompare { result, operation, left, right, ty, span }
                }));
            }
            BackendValueType::Integer { signed, .. } => signed,
            BackendValueType::Bool => false,
            _ => return Err(unsupported(span, "internal error: a comparison without numbers")),
        };
        Ok(self.made(BackendValueType::Bool, |result| BackendInstruction::IntegerCompare {
            result,
            operation,
            left,
            right,
            signed,
            span,
        }))
    }

    /// The scalar `operand` as a value of the type `target`. A number that is written and that the
    /// target holds is the constant of that type; any other one is checked when the program runs.
    /// REQ-CG-0066, REQ-CG-0067
    pub(super) fn cast(
        &mut self,
        operand: &Operand,
        target: TypeId,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let target_type = self.types.word(target, span)?;
        if let Operand::Constant(Constant::Integer { magnitude, negative, .. }) = operand {
            let number = LiteralNumber { negative: *negative, magnitude: *magnitude };
            if target_type.holds_number(number) {
                let (magnitude, negative) = (*magnitude, *negative);
                return self.constant(&Constant::Integer { magnitude, negative, ty: target }, span);
            }
        }
        let source = self.operand(operand, span)?;
        let source_type = self.values.ty(source);
        let is_integer = |ty| matches!(ty, BackendValueType::Integer { .. });
        if !(is_integer(source_type) && is_integer(target_type)) {
            return Err(unsupported(span, "internal error: a cast between other types"));
        }
        Ok(self.converted(source, target_type, span))
    }

    /// The integer or the `Bool` `value` as a value of the integer type `target_type`.
    pub(super) fn converted(
        &mut self,
        value: BackendValueId,
        target_type: BackendValueType,
        span: SourceSpan,
    ) -> BackendValueId {
        let source_type = self.values.ty(value);
        if source_type == target_type {
            return value;
        }
        self.made(target_type, |result| BackendInstruction::IntegerCast {
            result,
            source: value,
            source_type,
            target_type,
            span,
        })
    }
}
