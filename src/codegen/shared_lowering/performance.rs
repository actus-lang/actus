use std::collections::BTreeMap;

use crate::ast::{
    ExternalVerbDecl, OwnerBody, PerformDecl, Program, ReturnAccess, ReturnType, Role, TypeName,
    VerbDecl,
};
use crate::semantic::{BodyResolutions, ProgramResolutions};

use super::super::{
    BackendBlockId, BackendContractError, BackendFunction, BackendLayoutProvider, BackendSignature,
    BackendSymbolBindings, BackendValueType, SymbolIdentity,
};
use super::expression::SharedExpressionProvider;
use super::external_callees::ExternalCallee;
use super::{SharedDeclarations, lower_shared_verb};

struct PerformanceLoweringContext<'a, 'program, L: BackendLayoutProvider + ?Sized> {
    namespace: &'a str,
    layouts: &'a L,
    declarations: &'a SharedDeclarations<'program>,
    cleanup: super::CleanupInputs<'a>,
    external_callees: &'a BTreeMap<String, ExternalCallee>,
    bindings: Option<&'a BackendSymbolBindings>,
}

pub(super) fn performance_dispatch_maps(
    performances: &[(&PerformDecl, &VerbDecl)],
    signatures: &[BackendSignature],
) -> BTreeMap<(String, String), SymbolIdentity> {
    performances
        .iter()
        .zip(signatures)
        .map(|((perform, method), signature)| {
            let target = perform.target.canonical_lookup_key();
            let key = super::receiver_calls::performance_key(&perform.role_name, &target);
            ((key, method.name.clone()), signature.symbol.clone())
        })
        .collect()
}

pub(super) fn shared_return_nominal_types(
    verbs: &[&VerbDecl],
    externals: &[&ExternalVerbDecl],
) -> BTreeMap<String, Option<TypeName>> {
    verbs
        .iter()
        .map(|verb| (verb.name.clone(), given_type(verb.return_type.as_ref())))
        .chain(
            externals
                .iter()
                .map(|external| (external.name.clone(), given_type(external.return_type.as_ref()))),
        )
        .collect()
}

/// The type of what a callee gives back; a view (`-> abs T`) has its role.
pub(super) fn given_type(return_type: Option<&ReturnType>) -> Option<TypeName> {
    let ReturnType { ty, access, .. } = return_type?;
    let role = (*access == ReturnAccess::Abs).then_some(Role::Abs);
    Some(TypeName { reference_role: role.or_else(|| ty.reference_role.clone()), ..ty.clone() })
}

/// The functions of `program`, whose calls and variants name what `resolutions` holds: its verbs,
/// then the methods that it performs itself.
pub(super) fn lower_shared_functions(
    namespace: &str,
    (program, resolutions): (&Program, &ProgramResolutions),
    entry_name: Option<&str>,
    layouts: &impl BackendLayoutProvider,
    declarations: &SharedDeclarations<'_>,
    cleanup: super::CleanupInputs<'_>,
    external_callees: &BTreeMap<String, ExternalCallee>,
    bindings: Option<&BackendSymbolBindings>,
) -> Result<Vec<BackendFunction>, BackendContractError> {
    let context = PerformanceLoweringContext {
        namespace,
        layouts,
        declarations,
        cleanup,
        external_callees,
        bindings,
    };
    let mut functions =
        Vec::with_capacity(declarations.verbs.len() + declarations.performances.len());
    let verbs = program.owners().filter_map(|owner| match owner.body {
        OwnerBody::Verb(verb) => Some((verb, resolutions.body(owner.id))),
        _ => None,
    });
    for (verb, resolutions) in verbs {
        functions.push(lower_shared_verb(
            namespace,
            (verb, resolutions),
            entry_name,
            layouts,
            cleanup,
            &declarations.return_types,
            &declarations.return_nominal_types,
            &declarations.return_payload_types,
            &declarations.performance_symbols,
            &declarations.parameter_modes,
            &declarations.parameters,
            external_callees,
            bindings,
            &declarations.dynamic,
        )?);
    }
    let methods = program.owners().filter_map(|owner| match owner.body {
        OwnerBody::Method { perform, method } => {
            Some((perform, method, resolutions.body(owner.id)))
        }
        _ => None,
    });
    for ((perform, method, resolutions), signature) in
        methods.zip(&declarations.performance_signatures)
    {
        if !perform.module_import {
            functions.push(lower_shared_performance(&context, (method, resolutions), signature)?);
        }
    }
    Ok(functions)
}

fn lower_shared_performance<L: BackendLayoutProvider>(
    context: &PerformanceLoweringContext<'_, '_, L>,
    (method, resolutions): (&VerbDecl, Option<&BodyResolutions>),
    signature: &BackendSignature,
) -> Result<BackendFunction, BackendContractError> {
    let symbol = signature.symbol.clone();
    let returned = signature.return_value.ty;
    let mut provider = SharedExpressionProvider::new(
        context.namespace,
        method,
        symbol.clone(),
        (returned != BackendValueType::Unit).then_some(returned),
        context.layouts,
        &context.declarations.return_types,
        &context.declarations.return_nominal_types,
        &context.declarations.return_payload_types,
        &context.declarations.parameter_modes,
        &context.declarations.parameters,
        &context.declarations.performance_symbols,
        context.external_callees,
        context.bindings,
        &context.declarations.dynamic,
        context.cleanup.1.verb(&method.name, method.span),
    )
    .naming(resolutions);
    let mut function = super::lower_verb_with_expressions_as(
        symbol,
        method,
        context.layouts,
        &mut provider,
        BackendBlockId(0),
    )?;
    function.cleanup = context
        .cleanup
        .0
        .iter()
        .filter(|plan| plan.span.start >= method.span.start && plan.span.end <= method.span.end)
        .cloned()
        .collect();
    function.validate()?;
    Ok(function)
}
