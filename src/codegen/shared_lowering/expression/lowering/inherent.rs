use super::*;
use crate::ast::BinaryOp;

pub(in crate::codegen::shared_lowering) fn lower_unit_call(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    calls::lower_unit_call(provider, expression, instructions)
}

impl SharedExpressionProvider<'_> {
    pub(in crate::codegen::shared_lowering) fn return_type_for(
        &self,
        callee: &str,
    ) -> Option<Option<BackendValueType>> {
        self.return_types.get(callee).copied()
    }

    pub(in crate::codegen::shared_lowering) fn call_returns_unit(&self, callee: &str) -> bool {
        self.return_type_for(callee).is_some_and(|return_type| return_type.is_none())
    }

    /// Lowers a unary operation. REQ-CG-0048: the negation of an integer literal is lowered as
    /// one constant, which is the negation itself and has its identity.
    pub(in crate::codegen::shared_lowering::expression) fn lower_unary(
        &mut self,
        expression: &Expr,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        let Expr::Unary { operator, expression, span, id } = expression else {
            return Err(unsupported(expression_span(expression), "unary expression expected"));
        };
        if let (UnaryOp::Negate, Expr::Integer { value, suffix, span: literal_span, .. }) =
            (operator, expression.as_ref())
        {
            // `-N` is one constant, so the type minimum needs no runtime negation.
            let negated = Expr::Integer {
                value: format!("-{value}"),
                suffix: suffix.clone(),
                span: *literal_span,
                id: *id,
            };
            return self.lower_expression(&negated, instructions);
        }
        let operand = self.lower_expression(expression, instructions)?;
        if let Some(float_type @ BackendValueType::Float { .. }) = self.value_type(operand) {
            return self.lower_float_negation(*operator, operand, float_type, *span, instructions);
        }
        let operation = match operator {
            UnaryOp::Negate => BackendIntegerUnaryOp::TrappingNegate,
            UnaryOp::WrappingNegate => BackendIntegerUnaryOp::Negate,
            UnaryOp::LogicalNot => BackendIntegerUnaryOp::LogicalNot,
            UnaryOp::BitwiseNot => BackendIntegerUnaryOp::BitwiseNot,
        };
        let result = self.allocate();
        let result_type = if matches!(operator, UnaryOp::LogicalNot) {
            BackendValueType::Bool
        } else {
            self.value_type(operand)
                .ok_or_else(|| unsupported(*span, "integer unary operand type is unavailable"))?
        };
        self.remember_value(result, result_type);
        instructions.push(BackendInstruction::IntegerUnary {
            result,
            operation,
            operand,
            ty: result_type,
            span: *span,
        });
        Ok(result)
    }

    /// Unary `-` on a float is IEEE negation; no other unary operator takes a float.
    fn lower_float_negation(
        &mut self,
        operator: UnaryOp,
        operand: BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        if !matches!(operator, UnaryOp::Negate) {
            return Err(unsupported(span, "only `-` applies to a float operand"));
        }
        let result = self.allocate();
        self.remember_value(result, ty);
        instructions.push(BackendInstruction::FloatNegate { result, operand, ty, span });
        Ok(result)
    }

    pub(in crate::codegen::shared_lowering::expression) fn lower_binary(
        &mut self,
        expression: &Expr,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        let Expr::Binary { left, operator, right, span, .. } = expression else {
            return Err(unsupported(expression_span(expression), "binary expression expected"));
        };
        let (left_literal, right_literal) =
            (left.is_plain_integer_literal(), right.is_plain_integer_literal());
        let left = self.lower_expression(left, instructions)?;
        let right = self.lower_expression(right, instructions)?;
        // A literal on the left takes the type of the other operand. Without
        // this, a binding that holds a constant would look like the literal and
        // be retyped to `Int` instead (ADR-0119).
        let left = match self.value_type(right) {
            Some(right_type)
                if left_literal
                    && !right_literal
                    && !matches!(operator, BinaryOp::ShiftLeft | BinaryOp::ShiftRight) =>
            {
                super::super::state::retype_integer_literal(self, left, right_type, instructions)
            }
            _ => left,
        };
        let Some(operation) = BackendIntegerBinaryOp::from_source(*operator) else {
            return self.lower_compare(left, right, *operator, *span, instructions);
        };
        self.lower_integer_binary(operation, left, right, *span, instructions)
    }
}
