use crate::lexer::SourceSpan;

use super::super::super::{
    BackendContractError, BackendInstruction, BackendIntegerBinaryOp, BackendValueId,
    BackendValueType,
};
use super::super::bodies::push_operation_traps;
use super::SharedExpressionProvider;

impl SharedExpressionProvider<'_> {
    pub(super) fn lower_integer_binary_impl(
        &mut self,
        operation: BackendIntegerBinaryOp,
        left: BackendValueId,
        right: BackendValueId,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        // A shift count keeps its own type; every other operation takes both
        // operands at one type.
        let (left, right) = if matches!(
            operation,
            BackendIntegerBinaryOp::ShiftLeft | BackendIntegerBinaryOp::ShiftRight
        ) {
            (left, right)
        } else {
            super::state::unify_literal_operands(self, left, right, instructions)
        };
        let operand_type =
            self.value_type(left).unwrap_or(BackendValueType::Integer { signed: true, width: 32 });
        let result_type = if matches!(
            operation,
            BackendIntegerBinaryOp::LogicalAnd | BackendIntegerBinaryOp::LogicalOr
        ) {
            BackendValueType::Bool
        } else {
            operand_type
        };
        push_operation_traps(operation, (left, right), operand_type, span, instructions);
        let result = self.allocate();
        self.remember_value(result, result_type);
        instructions.push(BackendInstruction::IntegerBinary {
            result,
            operation,
            left,
            right,
            ty: result_type,
            span,
        });
        Ok(result)
    }
}
