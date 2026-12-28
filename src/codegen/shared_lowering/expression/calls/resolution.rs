use crate::ast::NodeId;
use crate::codegen::BackendContractError;
use crate::lexer::SourceSpan;
use crate::semantic::{CallableId, Callee, LanguageAction, ResolvedCall};

use super::super::super::errors::unsupported;
use super::super::super::lowered_callees::LoweredCallee;
use super::super::SharedExpressionProvider;

/// What the call `call` names, as the analysis recorded it.
/// REQ-CG-0095
pub(super) fn resolved_call<'a>(
    provider: &SharedExpressionProvider<'a>,
    call: NodeId,
    span: SourceSpan,
) -> Result<&'a ResolvedCall, BackendContractError> {
    let recorded = provider.resolutions.and_then(|resolutions| resolutions.call(call));
    recorded.ok_or_else(|| {
        unsupported(span, "internal compiler error: no record says what this call names")
    })
}

/// The verb or the performed method `callable`, which the call at `span` names.
/// REQ-CG-0095
pub(super) fn lowered_callee<'a>(
    provider: &SharedExpressionProvider<'a>,
    callable: &CallableId,
    span: SourceSpan,
) -> Result<&'a LoweredCallee, BackendContractError> {
    provider.callees.of(callable).ok_or_else(|| {
        unsupported(span, "internal compiler error: the unit does not declare what this call names")
    })
}

/// Whether the call `call` names the action `action` of the language.
/// REQ-CG-0095
pub(in crate::codegen::shared_lowering::expression) fn names_action(
    provider: &SharedExpressionProvider<'_>,
    call: NodeId,
    action: LanguageAction,
) -> bool {
    let callee = provider.resolutions.and_then(|resolutions| resolutions.callee_of(call));
    callee == Some(&Callee::Language(action))
}
