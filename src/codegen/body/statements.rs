use super::super::{BackendContractError, BackendInstruction};
use super::provider::BackendExpressionProvider;
use crate::ast::{Expr, IntrinsicKind, lookup_call_intrinsic};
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
        if crate::ast::is_flush_call(callee, arguments) {
            provider.lower_expression(expression, instructions).map(|_| ())?;
            return Ok(());
        }
        if lookup_call_intrinsic(callee).is_some_and(|kind| {
            matches!(
                kind,
                IntrinsicKind::Append
                    | IntrinsicKind::BufferLength
                    | IntrinsicKind::Crc32
                    | IntrinsicKind::Crc32Matches
                    | IntrinsicKind::ValidateFixedFrame
                    | IntrinsicKind::Print
                    | IntrinsicKind::Eprint
                    | IntrinsicKind::Println
                    | IntrinsicKind::Eprintln
            )
        }) {
            provider.lower_expression(expression, instructions).map(|_| ())?;
            return Ok(());
        }
        if provider.call_produces_value(callee) {
            provider.lower_expression(expression, instructions).map(|_| ())?;
            return Ok(());
        }
        let place = (expression.span(), expression.id());
        provider.lower_unit_call(callee, arguments, place, instructions)?;
        return Ok(());
    }
    provider.lower_discarded_expression(expression, instructions)
}
