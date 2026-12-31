use std::collections::BTreeMap;

use crate::ast::VerbDecl;

use super::super::BackendPassingMode;
use super::{aggregate, state};
use crate::codegen::{BackendValueId, BackendValueType};

pub(super) struct ProviderParameterState {
    pub(super) parameters: BTreeMap<String, BackendValueId>,
    pub(super) scalar_loan_parameters:
        Vec<(String, BackendValueId, BackendValueId, BackendValueType)>,
    pub(super) aggregate_loan_parameters:
        BTreeMap<String, (BackendValueId, crate::codegen::BackendLayout)>,
    pub(super) value_types: BTreeMap<BackendValueId, BackendValueType>,
    pub(super) nominal_types: BTreeMap<BackendValueId, crate::ast::TypeName>,
    pub(super) enum_payload_types: BTreeMap<(BackendValueId, u32), BackendValueType>,
    /// The parameters that are `abs dynamic` role objects, with their role
    /// (REQ-CG-0012).
    pub(super) dynamic_objects: BTreeMap<BackendValueId, String>,
    /// The `erg` and `dat` parameters of a large aggregate, which own the heap block
    /// their caller handed over (REQ-CG-0027).
    pub(super) heap_owned_parameters: std::collections::BTreeSet<BackendValueId>,
    pub(super) next_value: u32,
}

pub(super) fn initialize(
    verb: &VerbDecl,
    layouts: &impl super::super::super::BackendLayoutProvider,
) -> ProviderParameterState {
    let mut parameters = verb
        .params
        .iter()
        .enumerate()
        .map(|(index, parameter)| (parameter.name.clone(), BackendValueId(index as u32)))
        .collect::<BTreeMap<_, _>>();
    let mut value_types = state::parameter_types(verb, layouts);
    let mut nominal_types = aggregate::parameter_nominal_types(verb, layouts);
    for (index, parameter) in verb.params.iter().enumerate() {
        nominal_types.insert(BackendValueId(index as u32), parameter.ty.clone());
    }
    let mut enum_payload_types = state::enum_payload_types(verb, layouts);
    let mut scalar_loan_parameters = Vec::new();
    let mut aggregate_loan_parameters = BTreeMap::new();
    let mut next_value = verb.params.len() as u32;
    for (index, parameter) in verb.params.iter().enumerate() {
        register_aggregate_loan(parameter, index, layouts, &mut aggregate_loan_parameters);
        if !is_scalar_loan(parameter, layouts) {
            continue;
        }
        apply_scalar_loan(
            parameter,
            BackendValueId(index as u32),
            &mut next_value,
            &mut parameters,
            &mut value_types,
            &mut nominal_types,
            &mut scalar_loan_parameters,
        );
    }
    // What a parameter is lent as is the value that is loaded from its place.
    for (_, address, loaded, _) in &scalar_loan_parameters {
        let payloads = enum_payload_types.iter().filter(|((value, _), _)| value == address);
        let loaded = payloads.map(|((_, variant), ty)| ((*loaded, *variant), *ty));
        enum_payload_types.extend(loaded.collect::<Vec<_>>());
    }
    let dynamic_objects = dynamic_parameters(verb);
    let heap_owned_parameters = transferred_large_parameters(verb, layouts);
    ProviderParameterState {
        dynamic_objects,
        heap_owned_parameters,
        parameters,
        scalar_loan_parameters,
        aggregate_loan_parameters,
        value_types,
        nominal_types,
        enum_payload_types,
        next_value,
    }
}

/// REQ-CG-0012: the parameters of `verb` that are `abs dynamic` role objects.
fn dynamic_parameters(verb: &VerbDecl) -> BTreeMap<BackendValueId, String> {
    verb.params
        .iter()
        .enumerate()
        .filter(|(_, parameter)| parameter.dispatch == crate::ast::DispatchMode::Dynamic)
        .map(|(index, parameter)| {
            (
                BackendValueId(index as u32),
                super::super::dynamic_dispatch::plain_role(&parameter.ty.name).to_owned(),
            )
        })
        .collect()
}

/// The `erg` and `dat` parameters of `verb` that take a large aggregate. The caller
/// hands each one over in a heap block of its own, which the verb owns as the
/// owner of the parameter: its exits release it, a move hands it on and a
/// `return` releases it once the value is in the caller's return slot.
/// REQ-CG-0027, REQ-CLEAN-0084
fn transferred_large_parameters(
    verb: &VerbDecl,
    layouts: &impl super::super::super::BackendLayoutProvider,
) -> std::collections::BTreeSet<BackendValueId> {
    verb.params
        .iter()
        .enumerate()
        .filter(|(_, parameter)| {
            let Ok(lowered) = crate::codegen::lower_parameter(parameter, layouts) else {
                return false;
            };
            matches!(
                (lowered.ty, lowered.passing),
                (
                    BackendValueType::Aggregate { .. },
                    BackendPassingMode::Indirect { layout }
                        | BackendPassingMode::OwnershipTransfer { layout },
                ) if layout.size >= crate::codegen::LARGE_AGGREGATE_THRESHOLD
            )
        })
        .map(|(index, _)| BackendValueId(index as u32))
        .collect()
}

fn register_aggregate_loan(
    parameter: &crate::ast::Param,
    index: usize,
    layouts: &impl super::super::super::BackendLayoutProvider,
    aggregate_loan_parameters: &mut BTreeMap<
        String,
        (BackendValueId, crate::codegen::BackendLayout),
    >,
) {
    let Ok(lowered) = crate::codegen::lower_parameter(parameter, layouts) else { return };
    if lowered.passing.lent_word(lowered.ty).is_some() {
        return;
    }
    if let BackendPassingMode::ExclusiveLoan { layout } = lowered.passing {
        aggregate_loan_parameters
            .insert(parameter.name.clone(), (BackendValueId(index as u32), layout));
    }
}

fn is_scalar_loan(
    parameter: &crate::ast::Param,
    layouts: &impl super::super::super::BackendLayoutProvider,
) -> bool {
    crate::codegen::lower_parameter(parameter, layouts)
        .is_ok_and(|lowered| lowered.passing.lent_word(lowered.ty).is_some())
}

fn apply_scalar_loan(
    parameter: &crate::ast::Param,
    address: BackendValueId,
    next_value: &mut u32,
    parameters: &mut BTreeMap<String, BackendValueId>,
    value_types: &mut BTreeMap<BackendValueId, BackendValueType>,
    nominal_types: &mut BTreeMap<BackendValueId, crate::ast::TypeName>,
    scalar_loan_parameters: &mut Vec<(String, BackendValueId, BackendValueId, BackendValueType)>,
) {
    let loaded = BackendValueId(*next_value);
    *next_value += 1;
    let ty = value_types[&address];
    parameters.insert(parameter.name.clone(), loaded);
    value_types.insert(loaded, ty);
    if let Some(type_name) = nominal_types.get(&address).cloned() {
        nominal_types.insert(loaded, type_name);
    }
    scalar_loan_parameters.push((parameter.name.clone(), address, loaded, ty));
}
