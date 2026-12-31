use crate::ast::Expr;
use crate::lexer::SourceSpan;

use super::super::errors::unsupported;
use super::super::scalar_types::scalar_backend_type;
use super::SharedExpressionProvider;
use crate::codegen::contract::LiteralNumber;
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendValueId,
    BackendValueType,
};

impl SharedExpressionProvider<'_> {
    /// A number that fits the target is the constant of that type. A number of an instance that
    /// does not fit stops the program where the cast is reached, like every other value.
    /// REQ-CG-0066
    pub(super) fn lower_constant_cast(
        &mut self,
        expression: &Expr,
        target: &crate::ast::TypeName,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        let Expr::Integer { value, .. } = expression else {
            return Err(unsupported(span, "constant integer casts require an integer literal"));
        };
        let target_type = scalar_backend_type(target)
            .ok_or_else(|| unsupported(span, "cast target is not a supported scalar integer"))?;
        let number = LiteralNumber::parse(value)
            .ok_or_else(|| unsupported(span, "cast source is not a valid integer literal"))?;
        if !target_type.holds_number(number) {
            return self.lower_runtime_cast(expression, target, span, instructions);
        }
        Ok(super::literals::integer_constant(self, target_type, number, span, instructions))
    }

    pub(super) fn lower_runtime_cast(
        &mut self,
        expression: &Expr,
        target: &crate::ast::TypeName,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        let source = self.lower_expression(expression, instructions)?;
        let source_type = self
            .value_type(source)
            .ok_or_else(|| unsupported(span, "cast source type is unavailable"))?;
        let target_type = scalar_backend_type(target)
            .ok_or_else(|| unsupported(span, "cast target is not a supported scalar integer"))?;
        if !matches!(source_type, BackendValueType::Integer { .. }) {
            return Err(unsupported(span, "cast source is not a supported scalar integer"));
        }
        let result = self.allocate();
        self.remember_value(result, target_type);
        instructions.push(BackendInstruction::IntegerCast {
            result,
            source,
            source_type,
            target_type,
            span,
        });
        Ok(result)
    }
}
