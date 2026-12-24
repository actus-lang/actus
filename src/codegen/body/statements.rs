use super::super::{BackendContractError, BackendInstruction};
use super::provider::BackendExpressionProvider;
use crate::ast::Expr;
use crate::lexer::SourceSpan;

pub(super) fn lower_expression_statement(
    provider: &mut impl BackendExpressionProvider,
    expression: &Expr,
    _statement_span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    // `drop(call);` evaluates the call like the statement `call;`, whose result the analyzer
    // recorded as a temporary to release.
    if let Some(operand) = crate::ast::explicit_discard_operand(expression) {
        return lower_expression_statement(provider, operand, _statement_span, instructions);
    }
    if let Expr::Call { callee, arguments, .. } = expression {
        if provider.call_produces_value(callee) {
            return provider.lower_expression(expression, instructions).map(|_| ());
        }
        let place = (expression.span(), expression.id());
        return provider.lower_unit_call(callee, arguments, place, instructions);
    }
    provider.lower_discarded_expression(expression, instructions)
}
