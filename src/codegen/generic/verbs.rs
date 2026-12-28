use std::collections::BTreeSet;

use crate::ast::{
    ExternalVerbDecl, GenericParam, PerformDecl, Program, TopLevelDecl, TypeName, VerbDecl,
    VerbInstance,
};
use crate::lexer::SourceSpan;
use crate::semantic::{GenericInstance, TypeSubstitution, WrittenVerb};

use super::instances::{CallBindings, call_bindings};
use super::type_names::canonical_type_name;
use super::verb_body::{specialize_block, specialize_param, specialize_return_type};
use crate::codegen::BackendEmitError;

/// Materializes the generic verbs of `program` for `instances`, which `expand_generic_instances`
/// gives. The resulting declarations have no generic parameters and can therefore enter a backend
/// declaration pipeline that consumes specialized programs.
/// REQ-CG-0054, REQ-CG-0057: `written` holds what each generic verb of `program` writes, as the
/// analysis of the written program read it; each instance keeps it.
pub(crate) fn specialize_program(
    program: &Program,
    instances: &[GenericInstance],
    written: &[WrittenVerb],
) -> Result<Program, BackendEmitError> {
    let calls = call_bindings(instances, None);
    let mut declarations = Vec::with_capacity(program.declarations.len());
    let mut external_instances = BTreeSet::new();
    for declaration in &program.declarations {
        match declaration {
            // An intrinsic has no body, so the unit that declares it has nothing to specialize.
            TopLevelDecl::ExternalVerb(verb)
                if verb.intrinsic().is_some() && !verb.module_import => {}
            TopLevelDecl::Verb(verb) if !verb.generic_parameters.is_empty() => {
                for specialized in specialize_verbs(verb, instances, written)? {
                    declarations.push(TopLevelDecl::Verb(specialized));
                }
            }
            TopLevelDecl::ExternalVerb(verb) if !verb.generic_parameters.is_empty() => {
                for specialized in specialize_external_verbs(verb, instances)? {
                    external_instances.insert(specialized.name.clone());
                    declarations.push(TopLevelDecl::ExternalVerb(specialized));
                }
            }
            TopLevelDecl::Verb(verb) => {
                declarations.push(TopLevelDecl::Verb(specialize_calls_in(verb, &calls)?));
            }
            TopLevelDecl::Perform(perform) if !perform.module_import => {
                let methods = perform
                    .methods
                    .iter()
                    .map(|method| specialize_calls_in(method, &calls))
                    .collect::<Result<_, _>>()?;
                declarations
                    .push(TopLevelDecl::Perform(PerformDecl { methods, ..perform.clone() }));
            }
            other => declarations.push(other.clone()),
        }
    }
    let declarations = super::specializations::unique_instances(declarations, &external_instances);
    let specialized = Program { file_metadata: program.file_metadata.clone(), declarations };
    specialized.assert_node_identities("after generic specialization");
    Ok(specialized)
}

/// BUG-0230: the non-generic verb or performed method `verb`
/// with each generic call of its body bound to the specialization it calls.
/// A performed method, such as a drop contract, calls a specialization like
/// any verb does.
fn specialize_calls_in(
    verb: &VerbDecl,
    calls: &CallBindings,
) -> Result<VerbDecl, BackendEmitError> {
    let substitution = substitution_of(&verb.name, &[], &[])?.with_call_bindings(calls.clone());
    Ok(VerbDecl { body: specialize_block(&verb.body, &substitution), ..verb.clone() })
}

/// The type parameters of the verb `name`, given `arguments`.
pub(super) fn substitution_of(
    name: &str,
    parameters: &[GenericParam],
    arguments: &[TypeName],
) -> Result<TypeSubstitution, BackendEmitError> {
    TypeSubstitution::for_type(name, parameters, arguments, SourceSpan::new(0, 0)).map_err(
        |error| {
            BackendEmitError(format!(
                "the specialization of `{name}` failed: {}",
                crate::diagnostics::render_unlocated_semantic_error(&error)
            ))
        },
    )
}

fn specialize_external_verbs(
    verb: &ExternalVerbDecl,
    instances: &[GenericInstance],
) -> Result<Vec<ExternalVerbDecl>, BackendEmitError> {
    let mut specialized = Vec::new();
    let mut names = BTreeSet::new();
    for instance in
        instances.iter().filter(|instance| super::identity::matches_external(instance, verb))
    {
        if names.insert(specialized_name(&verb.name, &instance.arguments)) {
            specialized.push(specialize_external_verb(verb, instance)?);
        }
    }
    Ok(specialized)
}

/// REQ-CG-0017, REQ-CG-0089: the name and the native name of an imported specialization come from the
/// verb it specializes, as this unit names it: the instance can be one of a call in another unit,
/// whose import binds the name of the call to another module.
pub(super) fn specialize_external_verb(
    verb: &ExternalVerbDecl,
    instance: &GenericInstance,
) -> Result<ExternalVerbDecl, BackendEmitError> {
    let substitution = substitution_of(&verb.name, &verb.generic_parameters, &instance.arguments)?;
    let native_symbol = if verb.module_import {
        // The native name comes from the verb the instance specializes, never
        // from the spelling of the call.
        Some(specialized_local_name(&verb.name, &instance.arguments))
    } else {
        Some(verb.native_symbol.clone().unwrap_or_else(|| verb.name.clone()))
    };
    Ok(ExternalVerbDecl {
        is_open: verb.is_open,
        doc: verb.doc.clone(),
        contract: verb.contract.clone(),
        unsafe_boundary: verb.unsafe_boundary,
        module_import: verb.module_import,
        abi: verb.abi,
        metadata: verb.metadata.clone(),
        name: specialized_name(&verb.name, &instance.arguments),
        native_symbol,
        provider_namespace: verb.provider_namespace.clone(),
        generic_parameters: Vec::new(),
        params: verb.params.iter().map(|param| specialize_param(param, &substitution)).collect(),
        return_type: verb
            .return_type
            .as_ref()
            .map(|return_type| specialize_return_type(return_type, &substitution)),
        span: verb.span,
        identity: verb.identity,
        instance: Some(VerbInstance {
            type_arguments: instance.arguments.clone(),
            void_values: BTreeSet::new(),
        }),
    })
}

fn specialize_verbs(
    verb: &VerbDecl,
    instances: &[GenericInstance],
    written: &[WrittenVerb],
) -> Result<Vec<VerbDecl>, BackendEmitError> {
    let written =
        written.iter().find(|written| verb.identity.is_some_and(|verb| written.verb == Some(verb)));
    let mut specialized = Vec::new();
    let mut names = BTreeSet::new();
    for instance in
        instances.iter().filter(|instance| super::identity::matches_verb(instance, verb))
    {
        if names.insert(specialized_local_name(&verb.name, &instance.arguments)) {
            specialized.push(specialize_verb(verb, instance, instances, written)?);
        }
    }
    Ok(specialized)
}

/// The instance of the generic verb `verb` for the type arguments of `instance`. REQ-CG-0089: it
/// has the identity of the verb.
/// REQ-CG-0057: `written` holds what the verb writes, as the analysis of the written program
/// read it. The instance names the payload slots that its constructors and its patterns stand
/// for there. REQ-CG-0054: it keeps the nodes at which the verb hands over a value of a type
/// parameter that the instance gives `Void`.
fn specialize_verb(
    verb: &VerbDecl,
    instance: &GenericInstance,
    instances: &[GenericInstance],
    written: Option<&WrittenVerb>,
) -> Result<VerbDecl, BackendEmitError> {
    let calls = call_bindings(instances, Some(&specialized_generic_name(instance)));
    let (parameters, arguments) = (&verb.generic_parameters, &instance.arguments);
    let slots = written.map(|written| written.slots.clone()).unwrap_or_default();
    let void_values = written.map(|written| written.void_values(parameters, arguments));
    let substitution = substitution_of(&verb.name, parameters, arguments)?
        .with_call_bindings(calls)
        .with_written_slots(slots);
    let made = VerbInstance {
        type_arguments: arguments.clone(),
        void_values: void_values.unwrap_or_default(),
    };
    Ok(VerbDecl {
        is_open: verb.is_open,
        doc: verb.doc.clone(),
        contract: verb.contract.clone(),
        metadata: verb.metadata.clone(),
        name: specialized_local_name(&verb.name, &instance.arguments),
        generic_parameters: Vec::new(),
        instance: Some(made),
        params: verb.params.iter().map(|param| specialize_param(param, &substitution)).collect(),
        return_type: verb
            .return_type
            .as_ref()
            .map(|return_type| specialize_return_type(return_type, &substitution)),
        body: specialize_block(&verb.body, &substitution),
        span: verb.span,
        identity: verb.identity,
        node_ids: verb.node_ids.clone(),
    })
}

pub(crate) fn specialized_generic_name(instance: &GenericInstance) -> String {
    specialized_name(&instance.name, &instance.arguments)
}

/// The name of the instance of the verb `name` for `arguments`. No other instance has it, and no
/// program can write it.
/// REQ-CG-0047
pub(super) fn specialized_name(name: &str, arguments: &[TypeName]) -> String {
    let arguments = arguments.iter().map(canonical_type_name).collect::<Vec<_>>().join(",");
    let encode = |byte: u8| match byte.is_ascii_alphanumeric() {
        true => char::from(byte).to_string(),
        false => format!("%{byte:02x}"),
    };
    format!("{name}%{}", arguments.bytes().map(encode).collect::<String>())
}

pub(super) fn specialized_local_name(name: &str, arguments: &[TypeName]) -> String {
    specialized_name(name.rsplit("::").next().unwrap_or(name), arguments)
}
