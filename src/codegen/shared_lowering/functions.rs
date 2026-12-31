//! The functions of a unit: its verbs, and the methods that its types perform.

use crate::ast::{OwnerBody, Program, VerbDecl};
use crate::semantic::{BodyResolutions, ProgramResolutions};

use super::declarations::SharedDeclarations;
use super::dynamic_dispatch::DynamicDispatch;
use super::errors::unsupported;
use super::expression::SharedExpressionProvider;
use super::lowered_callees::LoweredCallees;
use super::{
    BackendBlockId, BackendContractError, BackendFunction, BackendLayoutProvider, BackendSignature,
    BackendValueType, CleanupInputs, SymbolIdentity, SymbolKind, lower_verb_with_expressions_as,
};

/// What every body of a unit is lowered beside.
pub(super) struct UnitLowering<'a, L: BackendLayoutProvider> {
    pub(super) layouts: &'a L,
    pub(super) callees: &'a LoweredCallees,
    pub(super) dispatch: &'a DynamicDispatch,
    pub(super) cleanup: CleanupInputs<'a>,
}

/// The symbol of each verb of `declarations`: the verb `entry_name` is the entry of the program.
pub(super) fn verb_symbols(
    namespace: &str,
    declarations: &SharedDeclarations<'_>,
    entry_name: Option<&str>,
) -> Result<Vec<SymbolIdentity>, BackendContractError> {
    let symbols = declarations.verbs.iter().map(|(verb, _)| {
        match entry_name.filter(|name| *name == verb.name) {
            Some(_) => SymbolIdentity::entry(&verb.name),
            None => SymbolIdentity::new(namespace, SymbolKind::Verb, &verb.name),
        }
        .map_err(|error| unsupported(verb.span, error.to_string()))
    });
    symbols.collect()
}

/// The functions of `program`, whose calls and variants name what `resolutions` holds: its verbs,
/// which have the symbols `verb_symbols`, then the methods that it performs itself.
pub(super) fn lower_shared_functions(
    unit: &UnitLowering<'_, impl BackendLayoutProvider>,
    (program, resolutions): (&Program, &ProgramResolutions),
    declarations: &SharedDeclarations<'_>,
    verb_symbols: Vec<SymbolIdentity>,
) -> Result<Vec<BackendFunction>, BackendContractError> {
    let (mut verbs, mut methods) = (Vec::new(), Vec::new());
    for owner in program.owners() {
        let resolutions = resolutions.body(owner.id);
        match owner.body {
            OwnerBody::Verb(verb) => verbs.push((verb, resolutions)),
            OwnerBody::Method { method, .. } => methods.push((method, resolutions)),
            OwnerBody::Constant(_) | OwnerBody::Pack(_) => {}
        }
    }
    let verbs = verbs.into_iter().zip(&declarations.verbs).zip(verb_symbols);
    let verbs = verbs.map(|((body, (_, signature)), symbol)| (body, signature, symbol));
    let methods = methods.into_iter().zip(&declarations.performances);
    let methods = methods.filter(|(_, (perform, _, _))| !perform.module_import);
    let methods =
        methods.map(|(body, (_, _, signature))| (body, signature, signature.symbol.clone()));
    verbs
        .chain(methods)
        .map(|(body, signature, symbol)| lower_function(unit, body, signature, symbol))
        .collect()
}

/// The function `symbol` of `verb`, a verb or a performed method, whose calls and variants name
/// what `resolutions` holds.
fn lower_function(
    unit: &UnitLowering<'_, impl BackendLayoutProvider>,
    (verb, resolutions): (&VerbDecl, Option<&BodyResolutions>),
    signature: &BackendSignature,
    symbol: SymbolIdentity,
) -> Result<BackendFunction, BackendContractError> {
    let (cleanup_plans, schedule) = unit.cleanup;
    let returned = signature.return_value.ty;
    let mut provider = SharedExpressionProvider::new(
        verb,
        (returned != BackendValueType::Unit).then_some(returned),
        unit.layouts,
        unit.callees,
        unit.dispatch,
        schedule.verb(&verb.name, verb.span),
    )
    .naming(resolutions);
    let entry = BackendBlockId(0);
    let mut function =
        lower_verb_with_expressions_as(symbol, verb, unit.layouts, &mut provider, entry)?;
    // The instructions that release owners were emitted where each exit is lowered; the plans of
    // the verb stand on its function as metadata.
    let within = |plan: &&super::BackendCleanupPlan| {
        plan.span.start >= verb.span.start && plan.span.end <= verb.span.end
    };
    function.cleanup = cleanup_plans.iter().filter(within).cloned().collect();
    function.validate()?;
    Ok(function)
}
