//! The native form of `raw_slice(buffer: abs b, start: s, length: n)` (ADR-0146). The action
//! observes the buffer and yields a window onto part of it: a header that points into the
//! buffer's bytes and owns none of them. The header lives in a slot of the frame that holds the
//! view, so making a view allocates nothing and no cleanup ever frees it.

use crate::ast::{Argument, TypeName};
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendValueId,
    BackendValueType, SymbolIdentity,
};
use crate::lexer::SourceSpan;

use super::super::errors::unsupported;
use super::SharedExpressionProvider;
use super::buffer::{BUFFER_INDEX_OUTSIDE_LENGTH, checked_i32};

/// REQ-VIEW-0095: the bounds are checked when the view is made, and a view outside the buffer
/// traps with the message of a buffer index outside the length. REQ-CG-0021: the view is a
/// header in a slot of this frame, filled by the runtime from the buffer's own header.
/// REQ-VIEW-0096: the header starts at byte `start` and has the view's length, so `view[i]` and
/// `buffer_length` read it as a buffer. REQ-CLEAN-0063: nothing releases the slot or its bytes.
pub(super) fn lower_raw_slice(
    provider: &mut SharedExpressionProvider<'_>,
    operands: (&[Argument], &[usize]),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let [buffer, start, length] = lower_operands(provider, operands, span, instructions)?;
    let layout = crate::codegen::signature::view_header_layout(provider.layouts)
        .ok_or_else(|| unsupported(span, "no neutral layout is registered for `Buffer`"))?;
    let view = provider.allocate();
    instructions.push(BackendInstruction::AggregateConstruct {
        result: view,
        layout,
        fields: Vec::new(),
        span,
    });
    provider.remember_value(view, BackendValueType::Pointer);
    provider.remember_nominal_type(view, TypeName::builtin("Buffer", Vec::new(), None, span));
    let status = provider.allocate();
    provider.remember_value(status, BackendValueType::Integer { signed: true, width: 32 });
    instructions.push(BackendInstruction::Call {
        callee: SymbolIdentity::external_raw(crate::runtime::BUFFER_VIEW_SYMBOL)
            .map_err(|error| unsupported(span, error.to_string()))?,
        arguments: vec![view, buffer, start, length],
        result: Some(status),
        span,
    });
    instructions.push(BackendInstruction::TrapIfBufferIndexOutOfBounds {
        status,
        reason: BUFFER_INDEX_OUTSIDE_LENGTH.to_owned(),
        span,
    });
    Ok(view)
}

/// The buffer, the start and the length, lowered in the order the call writes them, which is
/// the order they are evaluated in; `places` holds the parameter that each argument stands for.
fn lower_operands(
    provider: &mut SharedExpressionProvider<'_>,
    (arguments, places): (&[Argument], &[usize]),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<[BackendValueId; 3], BackendContractError> {
    let mut operands = [None; 3];
    for (argument, place) in arguments.iter().zip(places) {
        let value = provider.lower_expression(&argument.expression, instructions)?;
        let value = match place {
            0 => value,
            _ => checked_i32(provider, value, span, instructions)?,
        };
        operands[*place] = Some(value);
    }
    match operands {
        [Some(buffer), Some(start), Some(length)] => Ok([buffer, start, length]),
        _ => Err(unsupported(span, "raw_slice requires a buffer, a start and a length")),
    }
}
