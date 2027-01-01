//! One function for each body of a unit.

use std::collections::BTreeMap;

use crate::ast::Role;
use crate::codegen::{
    BackendBlockId, BackendContractError, BackendFunction, BackendLayoutProvider, BackendSignature,
    BackendValueType, SymbolIdentity,
};
use crate::lexer::SourceSpan;
use crate::mira::{Body, LocalId, LocalKind, MissingRecord, bodies_of};
use crate::semantic::{Analysis, CallableId};

use super::super::declarations::SharedDeclarations;
use super::super::errors::unsupported;
use super::super::lowered_callees::LoweredCallees;
use super::blocks::{BodyLowering, LentWord};
use super::homes::{UnitTypes, Values};
use super::liveness::Liveness;

/// What every body of a unit is lowered beside.
pub(in crate::codegen::shared_lowering) struct BodyUnit<'a> {
    pub(in crate::codegen::shared_lowering) layouts: &'a dyn BackendLayoutProvider,
    pub(in crate::codegen::shared_lowering) callees: &'a LoweredCallees,
}

/// Whether the functions are made from the bodies. Until step M3 is done, a build with debug
/// assertions makes them from the bodies where `ACTUS_LOWERING=mira` says so, so that both ways
/// can be compared; every other build has one way.
pub(in crate::codegen::shared_lowering) fn is_lowered_from_mira() -> bool {
    cfg!(debug_assertions) && std::env::var_os("ACTUS_LOWERING").is_some_and(|way| way == "mira")
}

/// What this way does not make yet.
pub(super) fn not_lowered(span: SourceSpan, what: &str) -> BackendContractError {
    unsupported(span, format!("{what} is not lowered from MIRA yet"))
}

/// The functions of the callables that `analysis` judged: the verbs of `declarations`, which have
/// the symbols `verb_symbols`, and the methods that the unit performs itself.
/// REQ-CG-0117
pub(in crate::codegen::shared_lowering) fn lower_bodies(
    unit: &BodyUnit<'_>,
    analysis: &Analysis,
    declarations: &SharedDeclarations<'_>,
    verb_symbols: Vec<SymbolIdentity>,
) -> Result<Vec<BackendFunction>, BackendContractError> {
    let types = UnitTypes::of(&analysis.program, unit.layouts);
    let mut verbs = declarations.verbs.iter().map(|(_, signature)| signature).zip(verb_symbols);
    let methods = declarations.performances.iter();
    let mut methods = methods
        .filter(|(perform, _, _)| !perform.module_import)
        .map(|(_, _, signature)| (signature, signature.symbol.clone()));
    let functions = bodies_of(analysis).into_iter().map(|(_, body)| {
        let body = body.map_err(|MissingRecord { what, span }| {
            unsupported(span, format!("internal error: {what} is missing"))
        })?;
        let declared = match &body.callable {
            CallableId::Verb { .. } => verbs.next(),
            CallableId::Performed { .. } => methods.next(),
        };
        let (signature, symbol) = declared
            .ok_or_else(|| unsupported(body.span, "internal error: a body without a signature"))?;
        lower_body(&body, (&types, unit.callees), signature, symbol)
    });
    functions.collect()
}

/// The function `symbol` of `body`, whose caller hands the participants over as `signature` says.
/// REQ-CG-0117
fn lower_body(
    body: &Body,
    (types, callees): (&UnitTypes<'_>, &LoweredCallees),
    signature: &BackendSignature,
    symbol: SymbolIdentity,
) -> Result<BackendFunction, BackendContractError> {
    let (mut values, mut given, mut lent) = (Values::default(), BTreeMap::new(), BTreeMap::new());
    let parameters = body.locals.iter().enumerate();
    let parameters = parameters
        .filter(|(_, local)| matches!(local.kind, LocalKind::Parameter { .. }))
        .map(|(place, _)| LocalId(place));
    for (local, parameter) in parameters.zip(&signature.parameters) {
        match parameter.passing.lent_word(parameter.ty) {
            Some(ty) => {
                let address = values.allocate(BackendValueType::Pointer);
                let goes_back = parameter.role == Role::Ins;
                lent.insert(local, LentWord { address, ty, goes_back });
            }
            None => {
                given.insert(local, values.allocate(parameter.ty));
            }
        }
    }
    let goes_back = |local| lent.get(&local).is_some_and(|word: &LentWord| word.goes_back);
    let liveness = Liveness::of(body, goes_back);
    let lowering = BodyLowering {
        body,
        types,
        callees,
        values,
        given,
        lent,
        liveness,
        held: BTreeMap::new(),
        arriving: BTreeMap::new(),
        instructions: Vec::new(),
    };
    let signature = BackendSignature { symbol, ..signature.clone() };
    let function =
        signature.into_function(BackendBlockId(Body::ENTRY.0 as u32), lowering.blocks()?);
    function.validate()?;
    Ok(function)
}
