//! The values that a program writes.

use crate::codegen::contract::LiteralNumber;
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendIntegerBinaryOp, BackendValueId,
    BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::Constant;

use super::super::errors::unsupported;
use super::writer::FunctionWriter;

/// The number `number` of the type `ty`, whose values `allocate` names. One that 64 bits do not
/// hold is put together from its two halves.
/// REQ-CG-0074
pub(in crate::codegen::shared_lowering) fn integer_constant(
    allocate: &mut dyn FnMut(BackendValueType) -> BackendValueId,
    ty: BackendValueType,
    number: LiteralNumber,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let mut constant = |allocate: &mut dyn FnMut(BackendValueType) -> BackendValueId, ty, value| {
        let result = allocate(ty);
        instructions.push(BackendInstruction::Constant { result, ty, value, span });
        result
    };
    if let Some(value) = number.constant_value(ty) {
        return constant(allocate, ty, value);
    }
    let word = BackendValueType::Integer { signed: false, width: 64 };
    let high = constant(allocate, ty, (number.bits() >> 64) as u64);
    let count = constant(allocate, word, 64);
    let low = constant(allocate, word, number.bits() as u64);
    let [raised, extended, result] = [(); 3].map(|()| allocate(ty));
    let binary = |operation, result, left, right| BackendInstruction::IntegerBinary {
        result,
        operation,
        left,
        right,
        ty,
        span,
    };
    instructions.extend([
        binary(BackendIntegerBinaryOp::ShiftLeft, raised, high, count),
        BackendInstruction::IntegerCast {
            result: extended,
            source: low,
            source_type: word,
            target_type: ty,
            span,
        },
        binary(BackendIntegerBinaryOp::BitwiseOr, result, raised, extended),
    ]);
    result
}

impl FunctionWriter<'_> {
    /// The value of `constant`.
    /// REQ-CG-0074
    pub(super) fn constant(
        &mut self,
        constant: &Constant,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let ty = self.types.word(constant.ty(), span)?;
        match constant {
            Constant::Integer { magnitude, negative, .. } => {
                let number = LiteralNumber { negative: *negative, magnitude: *magnitude };
                if !ty.holds_number(number) {
                    return Err(unsupported(span, "internal error: a number beyond its type"));
                }
                let allocate = &mut |ty| self.values.allocate(ty);
                Ok(integer_constant(allocate, ty, number, span, &mut self.instructions))
            }
            Constant::Float { bits, .. } => {
                let bits = match ty {
                    // An `f32` is kept as the `f64` of the same number.
                    BackendValueType::Float { width: 32 } => {
                        u64::from((f64::from_bits(*bits) as f32).to_bits())
                    }
                    _ => *bits,
                };
                Ok(self.made(ty, |result| BackendInstruction::FloatConstant {
                    result,
                    ty,
                    bits,
                    span,
                }))
            }
            Constant::Bool { value, .. } => {
                let value = u64::from(*value);
                Ok(self.made(ty, |result| BackendInstruction::Constant { result, ty, value, span }))
            }
            Constant::String { value, .. } => {
                let value = value.clone();
                Ok(self.made(ty, |result| BackendInstruction::StringLiteral {
                    result,
                    value,
                    span,
                }))
            }
            Constant::Declared { .. } | Constant::Parameter { .. } | Constant::Nothing { .. } => {
                Err(unsupported(span, "internal error: a constant without its value"))
            }
        }
    }
}
