//! The parameters of every callee that a call names.

use std::collections::BTreeMap;

use crate::ast::Param;

use super::declarations::DeclarationInputs;
use super::{BackendPassingMode, BackendSignature, BackendValueType};

/// The parameters of each callee by its name: the name and the lowered type of
/// each, in declaration order.
pub(crate) type CalleeParameters = BTreeMap<String, Vec<(String, BackendValueType)>>;

pub(super) fn build_parameter_metadata(
    inputs: &DeclarationInputs<'_>,
) -> (BTreeMap<String, Vec<BackendPassingMode>>, CalleeParameters) {
    let parameter_modes = inputs
        .verbs
        .iter()
        .zip(&inputs.signatures)
        .map(|(verb, signature)| (verb.name.clone(), caller_modes(signature)))
        .chain(inputs.externals.iter().zip(&inputs.external_signatures).map(
            |(external, signature)| {
                let modes = match super::declarations::is_c_function(external) {
                    true => passing_modes(signature).cloned().collect(),
                    false => caller_modes(signature),
                };
                (external.name.clone(), modes)
            },
        ))
        .collect();
    let parameters = inputs
        .verbs
        .iter()
        .zip(&inputs.signatures)
        .map(|(verb, signature)| (verb.name.clone(), callee_parameters(&verb.params, signature)))
        .chain(inputs.externals.iter().zip(&inputs.external_signatures).map(
            |(external, signature)| {
                (external.name.clone(), callee_parameters(&external.params, signature))
            },
        ))
        .collect();
    (parameter_modes, parameters)
}

/// How a caller of `signature`, a verb or a role method, passes each argument. What an `erg`
/// parameter takes goes over to the verb like what a `dat` one takes.
/// REQ-CG-0027
pub(super) fn caller_modes(signature: &BackendSignature) -> Vec<BackendPassingMode> {
    let modes = passing_modes(signature).map(|mode| match mode {
        BackendPassingMode::Indirect { layout } => {
            BackendPassingMode::OwnershipTransfer { layout: *layout }
        }
        other => other.clone(),
    });
    modes.collect()
}

fn passing_modes(signature: &BackendSignature) -> impl Iterator<Item = &BackendPassingMode> {
    signature.parameters.iter().map(|parameter| &parameter.passing)
}

/// The name and the lowered type of each parameter of a callee.
pub(super) fn callee_parameters(
    declared: &[Param],
    signature: &BackendSignature,
) -> Vec<(String, BackendValueType)> {
    declared
        .iter()
        .zip(&signature.parameters)
        .map(|(parameter, lowered)| (parameter.name.clone(), lowered.ty))
        .collect()
}
