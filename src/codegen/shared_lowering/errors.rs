use crate::lexer::SourceSpan;

use super::super::{BackendContractError, BackendTargetContext, BackendUnsupportedOperation};

pub(super) fn unsupported(span: SourceSpan, reason: impl Into<String>) -> BackendContractError {
    unsupported_operation(span, "semantic-lowering", reason)
}

pub(super) fn unsupported_operation(
    span: SourceSpan,
    operation: impl Into<String>,
    reason: impl Into<String>,
) -> BackendContractError {
    BackendContractError::Unsupported(BackendUnsupportedOperation::new(
        operation,
        span,
        BackendTargetContext {
            backend: "neutral-contract".to_owned(),
            target: "semantic-model".to_owned(),
        },
        reason,
    ))
}
