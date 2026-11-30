use crate::codegen::{BackendContractError, SymbolIdentity, SymbolKind};
use crate::lexer::SourceSpan;

use super::super::SharedExpressionProvider;

pub(super) fn callee_for(
    provider: &SharedExpressionProvider<'_>,
    callee: &str,
    span: SourceSpan,
) -> Result<SymbolIdentity, BackendContractError> {
    if let Some((method, type_key)) =
        super::super::super::receiver_calls::split_performance_callee(callee)
    {
        return performed_callee(provider, method, type_key, span);
    }
    if callee == provider.verb_name {
        return Ok(provider.current_symbol.clone());
    }
    provider
        .external_symbols
        .get(callee)
        .cloned()
        .or_else(|| {
            callee
                .rsplit_once("::")
                .and_then(|(_, member)| provider.external_symbols.get(member).cloned())
        })
        .or_else(|| {
            provider
                .bindings
                .map(|bindings| bindings.external_symbol(provider.namespace, callee))
                .filter(|symbol| *symbol != callee)
                .and_then(|symbol| SymbolIdentity::external_raw(symbol).ok())
        })
        .or_else(|| {
            provider
                .return_types
                .contains_key(callee)
                .then(|| SymbolIdentity::new(provider.namespace, SymbolKind::Verb, callee))
                .and_then(Result::ok)
        })
        .map_or_else(|| SymbolIdentity::new(provider.namespace, SymbolKind::Verb, callee), Ok)
        .map_err(|error| super::super::super::errors::unsupported(span, error.to_string()))
}

/// REQ-TYPE-0012: the symbol of the performed method that a call resolved to,
/// the one performance of the method name for a `dynamic` receiver.
fn performed_callee(
    provider: &SharedExpressionProvider<'_>,
    method: &str,
    type_key: &str,
    span: SourceSpan,
) -> Result<SymbolIdentity, BackendContractError> {
    let by_type = provider.performance_symbols.get(&(type_key.to_owned(), method.to_owned()));
    let mut by_name = provider
        .performance_symbols
        .iter()
        .filter(|((_, candidate), _)| candidate == method)
        .map(|(_, symbol)| symbol);
    let found = by_type.or_else(|| if type_key.is_empty() { by_name.next() } else { None });
    found.cloned().ok_or_else(|| {
        super::super::super::errors::unsupported(span, "performed method has no static symbol")
    })
}
