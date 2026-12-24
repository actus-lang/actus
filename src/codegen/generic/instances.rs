//! The generic instances of a program and the instance that each call reaches (ADR-0068).
//!
//! The analysis records the calls of each body: a call of a generic verb in the body of another
//! generic verb gives types that name that verb's parameters. An instance of the caller makes
//! the call for its own type arguments, so the same call reaches one instance of the callee for
//! each instance of the caller.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::ast::{Program, TypeIdentity};
use crate::codegen::BackendEmitError;
use crate::semantic::{GenericInstance, TypeSubstitution};

use super::identity::{called_from, generic_parameters_for};
use super::verbs::{specialized_generic_name, substitution_of};

/// The instances of generic verbs that `program` builds: the calls of the bodies that have no type
/// parameters, and from each of those the calls of the instance it reaches. An entry of a call
/// that an instance makes names that instance as its caller.
/// REQ-CG-0035
pub(crate) fn expand_generic_instances(
    program: &Program,
    recorded: &[GenericInstance],
) -> Result<Vec<GenericInstance>, BackendEmitError> {
    let (mut instances, calls): (Vec<_>, Vec<_>) =
        recorded.iter().cloned().partition(|instance| instance.caller.is_none());
    let mut pending = instances.iter().cloned().collect::<VecDeque<_>>();
    let mut expanded = BTreeSet::new();
    while let Some(caller) = pending.pop_front() {
        let name = specialized_generic_name(&caller);
        if !expanded.insert((name.clone(), caller.verb)) {
            continue;
        }
        let Some(parameters) = generic_parameters_for(program, &caller) else { continue };
        let substitution = substitution_of(&caller.name, parameters, &caller.arguments)?;
        for call in calls.iter().filter(|call| called_from(call, &caller)) {
            let reached = instance_of(call, &substitution, &name);
            pending.push_back(reached.clone());
            instances.push(reached);
        }
    }
    Ok(instances)
}

/// The instance that `call` reaches when the instance named `caller` makes it.
fn instance_of(
    call: &GenericInstance,
    substitution: &TypeSubstitution,
    caller: &str,
) -> GenericInstance {
    let arguments =
        call.arguments.iter().map(|argument| substitution.apply(argument)).collect::<Vec<_>>();
    let identity = TypeIdentity::from_verb_application(&call.name, &arguments);
    GenericInstance {
        canonical_key: identity.verb_key(),
        identity,
        arguments,
        caller: Some(caller.to_owned()),
        caller_verb: None,
        ..call.clone()
    }
}

/// The name of the instance that a call reaches, by the name it calls and where it is.
pub(super) type CallBindings = BTreeMap<(String, usize, usize), String>;

/// The calls of the body of one verb: of the instance named `caller`, or of a verb that has no
/// type parameters. The types of a call are recorded at the call too and are no call.
/// REQ-CG-0035, REQ-MOD-0031
pub(super) fn call_bindings(instances: &[GenericInstance], caller: Option<&str>) -> CallBindings {
    instances
        .iter()
        .filter(|instance| instance.caller.as_deref() == caller && !instance.is_of_a_type())
        .map(|instance| {
            let span = instance.call_span;
            let call = (instance.name.clone(), span.start, span.end);
            (call, specialized_generic_name(instance))
        })
        .collect()
}
