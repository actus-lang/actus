//! One function for each body of a unit.

use crate::ast::Role;
use crate::codegen::{
    BackendBlock, BackendBlockId, BackendContractError, BackendFunction, BackendInstruction,
    BackendLayoutProvider, BackendSignature, SymbolIdentity,
};
use crate::mira::{Body, LocalId, MissingRecord, bodies_of};
use crate::semantic::{Analysis, CallableId};

use super::super::declarations::SharedDeclarations;
use super::super::errors::unsupported;
use super::super::lowered_callees::LoweredCallees;
use super::blocks::BodyLowering;
use super::ends::EndFunctions;
use super::homes::{Home, UnitTypes, homes, is_parameter};
use super::liveness::Liveness;
use super::objects::DynamicObjects;

/// What the bodies of a unit call: the functions that end values, those of the callees, and the
/// methods of dynamic objects.
pub(super) type UnitParts<'a> = (&'a EndFunctions<'a>, &'a LoweredCallees, &'a DynamicObjects);

/// What every body of a unit is lowered beside.
pub(in crate::codegen::shared_lowering) struct BodyUnit<'a> {
    /// What the unit puts before the names of its functions.
    pub(in crate::codegen::shared_lowering) namespace: &'a str,
    pub(in crate::codegen::shared_lowering) layouts: &'a dyn BackendLayoutProvider,
    pub(in crate::codegen::shared_lowering) callees: &'a LoweredCallees,
}

/// Whether the functions are made from the bodies. Until step M3 is done, a build with debug
/// assertions makes them from the bodies where `ACTUS_LOWERING=mira` says so, so that both ways
/// can be compared; every other build has one way.
pub(in crate::codegen::shared_lowering) fn is_lowered_from_mira() -> bool {
    cfg!(debug_assertions) && std::env::var_os("ACTUS_LOWERING").is_some_and(|way| way == "mira")
}

/// The functions of the callables that `analysis` judged: the verbs of `declarations`, which have
/// the symbols `verb_symbols`, and the methods that the unit performs itself. The functions that end their values stand behind them.
/// REQ-CG-0117, REQ-CG-0125
pub(in crate::codegen::shared_lowering) fn lower_bodies(
    unit: &BodyUnit<'_>,
    analysis: &Analysis,
    declarations: &SharedDeclarations<'_>,
    verb_symbols: Vec<SymbolIdentity>,
) -> Result<Vec<BackendFunction>, BackendContractError> {
    let types = UnitTypes::of(analysis, unit.layouts);
    let ends = EndFunctions::of(&types, unit.callees, unit.namespace);
    let objects =
        DynamicObjects::of(&analysis.program, (unit.callees, unit.layouts), unit.namespace)?;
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
        lower_body(&body, (&ends, unit.callees, &objects), signature, symbol)
    });
    let mut functions = functions.collect::<Result<Vec<_>, _>>()?;
    functions.extend(ends.functions()?);
    Ok(functions)
}

/// The function `symbol` of `body`, whose caller hands the participants over as `signature` says.
/// REQ-CG-0012, REQ-CG-0117
fn lower_body(
    body: &Body,
    unit: UnitParts<'_>,
    signature: &BackendSignature,
    symbol: SymbolIdentity,
) -> Result<BackendFunction, BackendContractError> {
    let (ends, _, objects) = unit;
    let signature = BackendSignature { symbol, ..signature.clone() };
    if let Some(participant) = objects.never_made(body) {
        let role = ends.types.named(participant.held().owned(), body.span);
        let reason = format!("no program makes a dynamic object of the role `{role}`");
        let trap = BackendInstruction::Trap { reason, span: body.span };
        let id = BackendBlockId(Body::ENTRY.0 as u32);
        let block = BackendBlock { id, parameters: Vec::new(), instructions: vec![trap] };
        let function = signature.into_function(id, vec![block]);
        function.validate()?;
        return Ok(function);
    }
    let homes = homes(body, ends.types)?;
    let parameters = body.locals.iter().enumerate().filter(|(_, local)| is_parameter(local));
    let lent = parameters.zip(&signature.parameters).filter(|((place, _), parameter)| {
        let is_word = matches!(homes[*place], Home::Word(..));
        is_word
            && parameter.role == Role::Ins
            && parameter.passing.lent_word(parameter.ty).is_some()
    });
    let returned = lent.map(|((place, _), _)| LocalId(place)).chain(body.result());
    let liveness = Liveness::of(body, &homes, &returned.collect::<Vec<_>>());
    let lowering = BodyLowering::new(body, unit, &homes, liveness);
    let blocks = lowering.blocks(&signature)?;
    let function = signature.into_function(BackendBlockId(Body::ENTRY.0 as u32), blocks);
    function.validate()?;
    Ok(function)
}
