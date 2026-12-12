//! The verbs that a unit declares without a body: what performs a call of one.

use std::collections::BTreeMap;

use super::SymbolIdentity;
use super::declarations::is_c_function;
use crate::ast::{ExternalVerbDecl, IntrinsicVerb};

/// What a call of a verb declared without a body names.
#[derive(Clone, Debug)]
pub(crate) enum ExternalCallee {
    /// The function of this symbol in another unit.
    Function(SymbolIdentity),
    /// The C function of this symbol.
    CFunction(SymbolIdentity),
    /// REQ-TYPE-0043: an action that the language performs, which has no symbol.
    Intrinsic(IntrinsicVerb),
}

/// What a call of each verb that the unit declares without a body names.
pub(crate) fn external_callees(
    symbols: &BTreeMap<String, SymbolIdentity>,
    externals: &[&ExternalVerbDecl],
    intrinsics: &BTreeMap<String, IntrinsicVerb>,
) -> BTreeMap<String, ExternalCallee> {
    let in_c = |name: &str| {
        externals.iter().any(|external| external.name == name && is_c_function(external))
    };
    let functions = symbols.iter().map(|(name, symbol)| {
        let callee = match in_c(name) {
            true => ExternalCallee::CFunction(symbol.clone()),
            false => ExternalCallee::Function(symbol.clone()),
        };
        (name.clone(), callee)
    });
    let intrinsics = intrinsics
        .iter()
        .map(|(name, intrinsic)| (name.clone(), ExternalCallee::Intrinsic(*intrinsic)));
    functions.chain(intrinsics).collect()
}
