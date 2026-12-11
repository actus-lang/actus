//! The verbs that a unit declares without a body: what performs a call of one.

use std::collections::BTreeMap;

use super::SymbolIdentity;
use crate::ast::IntrinsicVerb;

/// What a call of a verb declared without a body names.
#[derive(Clone, Debug)]
pub(crate) enum ExternalCallee {
    /// The function of this symbol, in C or in another unit.
    Function(SymbolIdentity),
    /// REQ-TYPE-0043: an action that the language performs, which has no symbol.
    Intrinsic(IntrinsicVerb),
}

/// What a call of each verb that the unit declares without a body names.
pub(crate) fn external_callees(
    symbols: &BTreeMap<String, SymbolIdentity>,
    intrinsics: &BTreeMap<String, IntrinsicVerb>,
) -> BTreeMap<String, ExternalCallee> {
    let functions = symbols
        .iter()
        .map(|(name, symbol)| (name.clone(), ExternalCallee::Function(symbol.clone())));
    let intrinsics = intrinsics
        .iter()
        .map(|(name, intrinsic)| (name.clone(), ExternalCallee::Intrinsic(*intrinsic)));
    functions.chain(intrinsics).collect()
}
