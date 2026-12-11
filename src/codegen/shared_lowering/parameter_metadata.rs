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
        .map(|(verb, signature)| {
            (
                verb.name.clone(),
                signature.parameters.iter().map(|parameter| parameter.passing.clone()).collect(),
            )
        })
        .chain(inputs.externals.iter().zip(&inputs.external_signatures).map(
            |(external, signature)| {
                (
                    external.name.clone(),
                    signature
                        .parameters
                        .iter()
                        .map(|parameter| parameter.passing.clone())
                        .collect(),
                )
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
