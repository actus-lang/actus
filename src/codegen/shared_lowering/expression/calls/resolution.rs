use crate::codegen::{BackendContractError, SymbolIdentity, SymbolKind};
use crate::lexer::SourceSpan;

use super::super::super::errors::unsupported;
use super::super::super::external_callees::ExternalCallee;
use super::super::SharedExpressionProvider;
use crate::ast::IntrinsicVerb;

/// The symbol a call names. A verb that this unit declares is the verb a bare name
/// means, before any binding of a source name that another unit also gave a symbol
/// (BUG-0195, REQ-MOD-0008).
pub(super) fn callee_for(
    provider: &SharedExpressionProvider<'_>,
    callee: &str,
    span: SourceSpan,
) -> Result<SymbolIdentity, BackendContractError> {
    if let Some((method, key)) =
        super::super::super::receiver_calls::split_performance_callee(callee)
    {
        return performed_callee(provider, method, key, span);
    }
    // A performed method is called by a name of its own, so a call of its bare name is one of a
    // verb that has this name too.
    let in_verb = provider.current_symbol.kind() != SymbolKind::Performance;
    if in_verb && callee == provider.verb_name {
        return Ok(provider.current_symbol.clone());
    }
    let external = match external_callee(provider, callee) {
        Some(ExternalCallee::Function(symbol) | ExternalCallee::CFunction(symbol)) => {
            Some(symbol.clone())
        }
        Some(ExternalCallee::Intrinsic(intrinsic)) => {
            return Err(unsupported(
                span,
                format!(
                    "internal compiler error: the intrinsic `{}` is called like a function",
                    intrinsic.name()
                ),
            ));
        }
        None => None,
    };
    external
        .or_else(|| {
            provider
                .return_types
                .contains_key(callee)
                .then(|| SymbolIdentity::new(provider.namespace, SymbolKind::Verb, callee))
                .and_then(Result::ok)
        })
        .or_else(|| {
            provider
                .bindings
                .map(|bindings| bindings.external_symbol(provider.namespace, callee))
                .filter(|symbol| *symbol != callee)
                .and_then(|symbol| SymbolIdentity::external_raw(symbol).ok())
        })
        .map_or_else(|| SymbolIdentity::new(provider.namespace, SymbolKind::Verb, callee), Ok)
        .map_err(|error| unsupported(span, error.to_string()))
}

/// What `callee` names among the verbs that the unit declares without a body.
/// REQ-MOD-0026
fn external_callee<'a>(
    provider: &SharedExpressionProvider<'a>,
    callee: &str,
) -> Option<&'a ExternalCallee> {
    provider.external_callees.get(callee)
}

/// REQ-TYPE-0043: the action of the language that a call of `callee` performs.
pub(super) fn intrinsic_callee(
    provider: &SharedExpressionProvider<'_>,
    callee: &str,
) -> Option<IntrinsicVerb> {
    match external_callee(provider, callee) {
        Some(ExternalCallee::Intrinsic(intrinsic)) => Some(*intrinsic),
        Some(ExternalCallee::Function(_) | ExternalCallee::CFunction(_)) | None => None,
    }
}

/// Whether `callee` is a C function.
pub(super) fn is_c_function(provider: &SharedExpressionProvider<'_>, callee: &str) -> bool {
    matches!(external_callee(provider, callee), Some(ExternalCallee::CFunction(_)))
}

/// REQ-TYPE-0012: the symbol of the performed method that a call resolved to.
/// A call on a `dynamic` receiver has no static symbol; it is dispatched
/// through the vtable of the receiver (REQ-CG-0012).
fn performed_callee(
    provider: &SharedExpressionProvider<'_>,
    method: &str,
    key: &str,
    span: SourceSpan,
) -> Result<SymbolIdentity, BackendContractError> {
    provider
        .performance_symbols
        .get(&(key.to_owned(), method.to_owned()))
        .cloned()
        .ok_or_else(|| unsupported(span, "performed method has no static symbol"))
}
