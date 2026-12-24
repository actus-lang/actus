use super::*;
use crate::ast::BinaryOp;
use crate::codegen::contract::LiteralNumber;

impl SharedExpressionProvider<'_> {
    pub(in crate::codegen::shared_lowering) fn return_type_for(
        &self,
        callee: &str,
    ) -> Option<Option<BackendValueType>> {
        self.return_types.get(callee).copied()
    }

    /// A participant of the type `type_name`, which is `Void`: a value without bytes. An instance
    /// that gives `Void` to a type parameter has one wherever its verb has a participant of that
    /// parameter, and binds it, hands it on and releases it like every other value.
    /// REQ-CG-0057
    pub(in crate::codegen::shared_lowering::expression) fn value_without_bytes(
        &mut self,
        type_name: &crate::ast::TypeName,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BackendValueId {
        let layout = crate::codegen::BackendLayout::EMPTY;
        let result = self.allocate_value(BackendValueType::Aggregate { layout });
        instructions.push(BackendInstruction::AggregateConstruct {
            result,
            layout,
            fields: Vec::new(),
            span,
        });
        self.remember_nominal_type(result, type_name.clone());
        result
    }

    /// Lowers a unary operation. REQ-CG-0048: the negation of an integer literal is lowered as
    /// one constant, which is the negation itself and has its identity. REQ-CG-0066: a number of
    /// an unsigned type, which only an instance has here, is negated by the run and its check.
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
            && let Some(number) = LiteralNumber::parse(&format!("-{value}"))
            && matches!(
                super::super::literals::integer_literal_type(suffix.as_deref(), number),
                BackendValueType::Integer { signed: true, .. }
            )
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
