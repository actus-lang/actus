use crate::lexer::SourceSpan;

use super::super::{
    BackendContractError, BackendInstruction, BackendLayout, BackendValueId, SymbolIdentity,
};
use super::errors::unsupported;
use super::expression::{SharedExpressionProvider, cleanup};

/// Stores `value` into `destination`, the place of an `ins` parameter that the
/// caller owns, after the release of the value the place held. The place of a
/// `Buffer` is its handle, which the caller keeps: the bytes move into it, and
/// the handle that brought them is what the planned release frees. A value in
/// a heap block of its own leaves the block behind, and it is freed. A value without bytes has
/// nothing to copy.
/// REQ-CLEAN-0089, REQ-CLEAN-0084, REQ-CLEAN-0100, BUG-0274
pub(super) fn assign_aggregate_loan(
    provider: &mut SharedExpressionProvider<'_>,
    destination: BackendValueId,
    value: BackendValueId,
    layout: BackendLayout,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let destination_is_buffer =
        provider.nominal_type(destination).is_some_and(|type_name| type_name.name == "Buffer");
    let source_is_buffer =
        provider.nominal_type(value).is_some_and(|type_name| type_name.name == "Buffer");
    if destination_is_buffer && source_is_buffer {
        instructions.push(BackendInstruction::Call {
            callee: SymbolIdentity::external_raw(crate::runtime::BUFFER_MOVE_SYMBOL)
                .map_err(|error| unsupported(span, error.to_string()))?,
            arguments: vec![destination, value],
            result: None,
            span,
        });
        cleanup::emit_replacement_of(provider, value, span, instructions);
    } else {
        cleanup::emit_replacement_of(provider, destination, span, instructions);
        if layout.size > 0 {
            instructions.push(BackendInstruction::MemoryCopy {
                destination,
                source: value,
                size: layout.size,
                alignment: layout.alignment,
                span,
            });
        }
        cleanup::release_moved_storage(provider, value, span, instructions);
    }
    Ok(())
}
