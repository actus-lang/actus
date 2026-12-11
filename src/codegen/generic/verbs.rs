use std::collections::HashMap;

use crate::ast::{
    ExternalVerbDecl, PerformDecl, Program, TopLevelDecl, TypeIdentity, TypeName, VerbDecl,
};
use crate::semantic::{GenericInstance, TypeSubstitution};

use super::type_names::canonical_type_name;
use super::verb_body::{specialize_block, specialize_param, specialize_return_type};
use crate::codegen::BackendEmitError;

/// Materializes generic verbs for concrete type applications discovered by the
/// semantic pass. The resulting declarations have no generic parameters and
/// can therefore enter a backend declaration pipeline that consumes specialized programs.
pub(crate) fn specialize_program(
    program: &Program,
    instances: &[GenericInstance],
) -> Result<Program, BackendEmitError> {
    let instances = expand_transitive_instances(program, instances)?;
    let call_bindings = unique_generic_call_bindings(program, &instances);
    let call_site_bindings = generic_call_site_bindings(&instances);
    let mut declarations = Vec::with_capacity(program.declarations.len());
    let mut external_instances = std::collections::HashSet::new();
    for declaration in &program.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) if !verb.generic_parameters.is_empty() => {
                for specialized in specialize_verbs(verb, &instances, &call_bindings)? {
                    declarations.push(TopLevelDecl::Verb(specialized));
                }
            }
            TopLevelDecl::ExternalVerb(verb) if !verb.generic_parameters.is_empty() => {
                for specialized in specialize_external_verbs(verb, &instances, &call_bindings)? {
                    external_instances.insert(specialized.name.clone());
                    declarations.push(TopLevelDecl::ExternalVerb(specialized));
                }
            }
            TopLevelDecl::Verb(verb) => {
                let calls = (&call_bindings, &call_site_bindings);
                declarations.push(TopLevelDecl::Verb(specialize_calls_in(verb, calls)?));
            }
            TopLevelDecl::Perform(perform) if !perform.module_import => {
                let calls = (&call_bindings, &call_site_bindings);
                let methods = perform
                    .methods
                    .iter()
                    .map(|method| match method.generic_parameters.is_empty() {
                        true => specialize_calls_in(method, calls),
                        false => Ok(method.clone()),
                    })
                    .collect::<Result<_, _>>()?;
                declarations
                    .push(TopLevelDecl::Perform(PerformDecl { methods, ..perform.clone() }));
            }
            other => declarations.push(other.clone()),
        }
    }
    let declarations = super::specializations::unique_instances(declarations, &external_instances);
    Ok(Program { file_metadata: program.file_metadata.clone(), declarations })
}

/// The bindings of the generic calls of a body to their specializations: by
/// callee name, and by callee name and call span.
type CallBindings<'a> = (&'a HashMap<String, String>, &'a HashMap<(String, usize, usize), String>);

/// BUG-0230: the non-generic verb or performed method `verb`
/// with each generic call of its body bound to the specialization it calls.
/// A performed method, such as a drop contract, calls a specialization like
/// any verb does.
fn specialize_calls_in(
    verb: &VerbDecl,
    (call_bindings, call_site_bindings): CallBindings<'_>,
) -> Result<VerbDecl, BackendEmitError> {
    let substitution =
        TypeSubstitution::for_type(&verb.name, &[], &[], crate::lexer::SourceSpan::new(0, 0))
            .map_err(|error| {
                BackendEmitError(format!(
                    "call specialization failed: {}",
                    crate::diagnostics::render_unlocated_semantic_error(&error)
                ))
            })?
            .with_call_bindings(call_bindings)
            .with_call_site_bindings(call_site_bindings);
    Ok(VerbDecl { body: specialize_block(&verb.body, &substitution), ..verb.clone() })
}

pub(crate) fn expand_generic_instances(
    program: &Program,
    instances: &[GenericInstance],
) -> Result<Vec<GenericInstance>, BackendEmitError> {
    expand_transitive_instances(program, instances)
}

fn generic_call_site_bindings(
    instances: &[GenericInstance],
) -> HashMap<(String, usize, usize), String> {
    instances
        .iter()
        .filter(|instance| instance.caller.is_none())
        .map(|instance| {
            (
                (instance.name.clone(), instance.call_span.start, instance.call_span.end),
                specialized_generic_name(instance),
            )
        })
        .collect()
}

fn unique_generic_call_bindings(
    program: &Program,
    instances: &[GenericInstance],
) -> HashMap<String, String> {
    let generic_names = program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) if !verb.generic_parameters.is_empty() => {
                Some(verb.name.as_str())
            }
            TopLevelDecl::ExternalVerb(verb) if !verb.generic_parameters.is_empty() => {
                Some(verb.name.as_str())
            }
            _ => None,
        })
        .collect::<std::collections::HashSet<_>>();
    let mut candidates = HashMap::<String, Vec<String>>::new();
    for instance in instances {
        let is_concrete =
            super::identity::generic_parameters_for(program, instance).is_some_and(|parameters| {
                instance
                    .arguments
                    .iter()
                    .all(|argument| !contains_generic_parameter(argument, parameters))
            });
        if generic_names.contains(instance.name.as_str()) && is_concrete {
            candidates
                .entry(instance.name.clone())
                .or_default()
                .push(specialized_generic_name(instance));
        }
    }
    candidates
        .into_iter()
        .filter_map(|(name, mut specialized)| {
            specialized.sort();
            specialized.dedup();
            (specialized.len() == 1).then(|| (name, specialized.remove(0)))
        })
        .collect()
}

fn expand_transitive_instances(
    program: &Program,
    instances: &[GenericInstance],
) -> Result<Vec<GenericInstance>, BackendEmitError> {
    let mut expanded = instances.to_vec();
    while expand_transitive_once(program, &mut expanded)? {
        // Keep expanding until the dependency graph reaches a fixed point.
    }
    Ok(expanded)
}

fn expand_transitive_once(
    program: &Program,
    expanded: &mut Vec<GenericInstance>,
) -> Result<bool, BackendEmitError> {
    let snapshot = expanded.clone();
    let mut changed = false;
    for caller_instance in snapshot.iter() {
        let Some(caller_parameters) =
            super::identity::generic_parameters_for(program, caller_instance)
        else {
            continue;
        };
        let substitution = TypeSubstitution::for_type(
            &caller_instance.name,
            caller_parameters,
            &caller_instance.arguments,
            crate::lexer::SourceSpan::new(0, 0),
        )
        .map_err(|error| {
            BackendEmitError(format!(
                "generic instance expansion failed: {}",
                crate::diagnostics::render_unlocated_semantic_error(&error)
            ))
        })?;
        for nested_template in snapshot
            .iter()
            .filter(|instance| super::identity::called_from(instance, caller_instance))
        {
            changed |= append_specialized_nested_instance(
                expanded,
                caller_instance,
                caller_parameters,
                &substitution,
                nested_template,
            );
        }
    }
    Ok(changed)
}

fn append_specialized_nested_instance(
    expanded: &mut Vec<GenericInstance>,
    caller_instance: &GenericInstance,
    caller_parameters: &[crate::ast::GenericParam],
    substitution: &TypeSubstitution,
    nested_template: &GenericInstance,
) -> bool {
    let arguments = nested_template
        .arguments
        .iter()
        .map(|argument| substitution.apply(argument))
        .collect::<Vec<_>>();
    if arguments.iter().any(|argument| contains_generic_parameter(argument, caller_parameters)) {
        return false;
    }
    let identity = TypeIdentity::from_verb_application(&nested_template.name, &arguments);
    let canonical_key = identity.verb_key();
    if expanded.iter().any(|instance| {
        instance.identity() == identity && instance.caller == Some(caller_instance.name.clone())
    }) {
        return false;
    }
    expanded.push(GenericInstance {
        name: nested_template.name.clone(),
        arguments,
        identity: identity.clone(),
        canonical_key,
        caller: Some(caller_instance.name.clone()),
        call_span: nested_template.call_span,
        verb: nested_template.verb,
        caller_verb: caller_instance.verb,
    });
    true
}

/// Whether `type_name` still names a type parameter: one of `parameters`, or one of another
/// generic verb, which its identity tells. A call that a generic verb makes with a type of its
/// own parameter (`zero[Option[U]]()` in `fresh[U]`) is an instance only once the caller is.
/// REQ-CG-0035
pub(super) fn contains_generic_parameter(
    type_name: &TypeName,
    parameters: &[crate::ast::GenericParam],
) -> bool {
    let is_parameter = match type_name.resolved_identity() {
        Some(identity) if identity.is_type_parameter() => true,
        Some(identity) if identity.declared_package().is_some() => false,
        _ => parameters.iter().any(|parameter| parameter.name == type_name.name),
    };
    is_parameter
        || type_name
            .arguments
            .iter()
            .any(|argument| contains_generic_parameter(argument, parameters))
}

fn specialize_external_verbs(
    verb: &ExternalVerbDecl,
    instances: &[GenericInstance],
    call_bindings: &HashMap<String, String>,
) -> Result<Vec<ExternalVerbDecl>, BackendEmitError> {
    let mut specialized = Vec::new();
    let mut names = std::collections::HashSet::new();
    for instance in
        instances.iter().filter(|instance| super::identity::matches_external(instance, verb))
    {
        if names.insert(specialized_generic_name(instance)) {
            specialized.push(specialize_external_verb(verb, instance, instances, call_bindings)?);
        }
    }
    Ok(specialized)
}

/// REQ-CG-0017: the native name of an imported specialization comes from the
/// verb it specializes.
pub(super) fn specialize_external_verb(
    verb: &ExternalVerbDecl,
    instance: &GenericInstance,
    instances: &[GenericInstance],
    call_bindings: &HashMap<String, String>,
) -> Result<ExternalVerbDecl, BackendEmitError> {
    let substitution = TypeSubstitution::for_type(
        &verb.name,
        &verb.generic_parameters,
        &instance.arguments,
        verb.span,
    )
    .map_err(|error| {
        BackendEmitError(format!(
            "generic verb substitution failed: {}",
            crate::diagnostics::render_unlocated_semantic_error(&error)
        ))
    })?;
    let call_bindings = nested_call_bindings(
        &verb.name,
        &verb.generic_parameters,
        instance,
        instances,
        call_bindings,
    )?;
    let substitution = substitution.with_call_bindings(&call_bindings);
    let specialized_name = specialized_generic_name(instance);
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
        name: specialized_name,
        native_symbol,
        provider_namespace: verb.provider_namespace.clone(),
        generic_parameters: Vec::new(),
        params: verb.params.iter().map(|param| specialize_param(param, &substitution)).collect(),
        return_type: verb
            .return_type
            .as_ref()
            .map(|return_type| specialize_return_type(return_type, &substitution)),
        span: verb.span,
        identity: None,
    })
}

fn specialize_verbs(
    verb: &VerbDecl,
    instances: &[GenericInstance],
    call_bindings: &HashMap<String, String>,
) -> Result<Vec<VerbDecl>, BackendEmitError> {
    let mut specialized = Vec::new();
    let mut names = std::collections::HashSet::new();
    for instance in
        instances.iter().filter(|instance| super::identity::matches_verb(instance, verb))
    {
        if names.insert(specialized_local_name(&verb.name, &instance.arguments)) {
            specialized.push(specialize_verb(verb, instance, instances, call_bindings)?);
        }
    }
    Ok(specialized)
}

fn specialize_verb(
    verb: &VerbDecl,
    instance: &GenericInstance,
    instances: &[GenericInstance],
    call_bindings: &HashMap<String, String>,
) -> Result<VerbDecl, BackendEmitError> {
    let substitution = TypeSubstitution::for_type(
        &verb.name,
        &verb.generic_parameters,
        &instance.arguments,
        verb.span,
    )
    .map_err(|error| {
        BackendEmitError(format!(
            "generic verb substitution failed: {}",
            crate::diagnostics::render_unlocated_semantic_error(&error)
        ))
    })?;
    let call_bindings = nested_call_bindings(
        &verb.name,
        &verb.generic_parameters,
        instance,
        instances,
        call_bindings,
    )?;
    let substitution = substitution.with_call_bindings(&call_bindings);
    Ok(VerbDecl {
        is_open: verb.is_open,
        doc: verb.doc.clone(),
        contract: verb.contract.clone(),
        metadata: verb.metadata.clone(),
        name: specialized_local_name(&verb.name, &instance.arguments),
        generic_parameters: Vec::new(),
        params: verb.params.iter().map(|param| specialize_param(param, &substitution)).collect(),
        return_type: verb
            .return_type
            .as_ref()
            .map(|return_type| specialize_return_type(return_type, &substitution)),
        body: specialize_block(&verb.body, &substitution),
        span: verb.span,
        identity: None,
    })
}

fn nested_call_bindings(
    caller_name: &str,
    parameters: &[crate::ast::GenericParam],
    caller_instance: &GenericInstance,
    instances: &[GenericInstance],
    inherited: &HashMap<String, String>,
) -> Result<HashMap<String, String>, BackendEmitError> {
    let substitution = TypeSubstitution::for_type(
        caller_name,
        parameters,
        &caller_instance.arguments,
        crate::lexer::SourceSpan::new(0, 0),
    )
    .map_err(|error| {
        BackendEmitError(format!(
            "nested generic substitution failed: {}",
            crate::diagnostics::render_unlocated_semantic_error(&error)
        ))
    })?;
    let mut bindings = inherited.clone();
    for template in instances.iter().filter(|instance| {
        super::identity::called_from(instance, caller_instance)
            && instance.arguments.iter().any(|argument| substitution.apply(argument) != *argument)
    }) {
        let arguments = template
            .arguments
            .iter()
            .map(|argument| substitution.apply(argument))
            .collect::<Vec<_>>();
        let identity = TypeIdentity::from_verb_application(&template.name, &arguments);
        if let Some(concrete) = instances.iter().find(|instance| instance.identity() == identity) {
            bindings.insert(template.name.clone(), specialized_generic_name(concrete));
        }
    }
    Ok(bindings)
}

pub(crate) fn specialized_generic_name(instance: &GenericInstance) -> String {
    format!("{}__{}", instance.name, encode_specialization_arguments(&instance.arguments))
}

pub(super) fn specialized_local_name(name: &str, arguments: &[TypeName]) -> String {
    format!(
        "{}__{}",
        name.rsplit("::").next().unwrap_or(name),
        encode_specialization_arguments(arguments)
    )
}

fn encode_specialization_arguments(arguments: &[TypeName]) -> String {
    arguments
        .iter()
        .map(canonical_type_name)
        .collect::<Vec<_>>()
        .join("_")
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() { character } else { '_' })
        .collect()
}
