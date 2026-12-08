//! The exits of a `?`: the path that leaves the verb with the operand's
//! `Err`, and the path of `return e?;` that leaves it with the `Ok` value.

use super::{BackendContractError, BackendExpressionProvider, BackendInstruction};

/// The instructions of a path that leaves the verb with `value` at a `?`:
/// the cleanup the analyzer planned for the exit at `exit` (the `?` itself,
/// or the `return` it is part of), the scalar loan write-backs, and the
/// return (ADR-0125).
pub(super) fn exit_return<P: BackendExpressionProvider>(
    provider: &mut P,
    value: super::BackendValueId,
    exit: crate::lexer::SourceSpan,
    span: crate::lexer::SourceSpan,
) -> Result<Vec<BackendInstruction>, BackendContractError> {
    let mut instructions = Vec::new();
    provider.emit_return_cleanup(exit, &mut instructions)?;
    provider.append_parameter_writebacks(&mut instructions);
    instructions.push(BackendInstruction::Return { value: Some(value), span });
    Ok(instructions)
}

/// The instructions of the `Err` path of a `?` whose operand is `source`:
/// the `Err` is moved into the layout of the verb's own `Result` when the
/// operand's `Result` has another layout (BUG-0220), and leaves the verb as
/// [`exit_return`] describes.
pub(super) fn exit_return_error<P: BackendExpressionProvider>(
    provider: &mut P,
    source: super::BackendValueId,
    exit: crate::lexer::SourceSpan,
    span: crate::lexer::SourceSpan,
) -> Result<Vec<BackendInstruction>, BackendContractError> {
    let mut instructions = Vec::new();
    let value = provider.lower_try_error_value(source, span, &mut instructions)?;
    instructions.extend(exit_return(provider, value, exit, span)?);
    Ok(instructions)
}
