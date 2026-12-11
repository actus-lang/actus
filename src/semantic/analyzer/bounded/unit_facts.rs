//! REQ-MOD-0022: the facts of the unit under analysis that the checks of the
//! whole program read (ADR-0149).

use std::collections::HashMap;

use crate::ast::{
    EnumPayload, PerformDecl, Program, StructFieldRole, TopLevelDecl, TypeName, VerbDecl,
};
use crate::lexer::SourceSpan;

use super::Analyzer;
use super::call_edges::role_key;
use super::call_names::CallNames;
use super::graph::{CallGraph, call_graph, performance_node, unresolved_call_graph};
use crate::semantic::analyzer::canonical_type_name;
use crate::semantic::program_facts::{
    Body, BodyId, Call, Callee, DropContract, Release, TypeShape, declaration_key, identity_key,
};
use crate::semantic::{
    CleanupAction, ReceiverCallTarget, ReplacedPlace, TypeSubstitution, UnitFacts,
};

/// The calls of a unit as its facts are built from them.
struct UnitCalls {
    /// The calls of each body, where a call of a role method is an edge to
    /// each performance of the unit that may answer it.
    graph: CallGraph,
    /// The same calls before the methods are resolved.
    unresolved: CallGraph,
    /// What each verb and performed method is, by call-graph node.
    nodes: HashMap<String, BodyId>,
    /// The type arguments of each call of a generic verb, by the generic verb
    /// whose body makes the call (none outside one), the callee and the call.
    arguments: HashMap<(Option<String>, String, usize, usize), Vec<TypeName>>,
}

impl Analyzer {
    /// REQ-MOD-0022: the bodies that `program` defines, with the owners that
    /// end in each and the calls it makes; the drop contracts it performs; and
    /// the parts of the types it knows. A verb it imports contributes nothing:
    /// its facts come from the unit that defines it.
    pub(in crate::semantic::analyzer) fn unit_facts(&self, program: &Program) -> UnitFacts {
        let calls = self.unit_calls(program);
        let mut bodies = Vec::new();
        let mut contracts = Vec::new();
        for declaration in &program.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) => {
                    bodies.push(self.verb_body(verb, &calls));
                }
                TopLevelDecl::Perform(perform) if !perform.module_import => {
                    for method in &perform.methods {
                        bodies.push(self.performed_body(perform, method, &calls));
                    }
                    contracts.extend(drop_contract(perform));
                }
                _ => {}
            }
        }
        UnitFacts { bodies, contracts, types: self.unit_types() }
    }

    fn unit_calls(&self, program: &Program) -> UnitCalls {
        let names = CallNames::resolved(
            program,
            &self.model.receiver_calls,
            &self.model.verb_receiver_calls,
        );
        let instances = self.generic_instances.instances().map(|instance| {
            let span = instance.call_span;
            let key = (instance.caller.clone(), instance.name.clone(), span.start, span.end);
            (key, instance.arguments.clone())
        });
        UnitCalls {
            graph: call_graph(program, &names),
            unresolved: unresolved_call_graph(program, &names),
            nodes: unit_nodes(program),
            arguments: instances.collect(),
        }
    }

    fn verb_body(&self, verb: &VerbDecl, calls: &UnitCalls) -> Body {
        let owner = (!verb.generic_parameters.is_empty()).then_some(verb.name.as_str());
        Body {
            id: calls.nodes[&verb.name].clone(),
            spelling: None,
            parameters: verb.generic_parameters.clone(),
            releases: self.releases_of(&verb.name, verb.span),
            calls: self.calls_of(&verb.name, owner, calls),
        }
    }

    fn performed_body(&self, perform: &PerformDecl, method: &VerbDecl, calls: &UnitCalls) -> Body {
        let node = performance_node(perform, &method.name);
        let target = canonical_type_name(&perform.target);
        let role = role_key(&perform.role_name);
        Body {
            id: calls.nodes[&node].clone(),
            spelling: Some(format!("`{target}`'s `{role}::{}`", method.name)),
            parameters: Vec::new(),
            releases: self.releases_of(&method.name, method.span),
            calls: self.calls_of(&node, None, calls),
        }
    }

    /// The calls of the body `node`, which is the generic verb `owner` if it is
    /// one, in source order. A call of a role method also reaches the
    /// performances of other units that can answer it (REQ-CLEAN-0086).
    fn calls_of(&self, node: &str, owner: Option<&str>, calls: &UnitCalls) -> Vec<Call> {
        let of = |graph: &CallGraph| graph.get(node).cloned().unwrap_or_default();
        let resolved = of(&calls.graph);
        let mut found = Vec::new();
        for (callee, span) in of(&calls.unresolved) {
            if let Some(call) = self.method_call(&callee, span) {
                found.push(call);
                continue;
            }
            // What a call that no analysis resolved can reach.
            let reached = resolved.iter().filter(|(target, at)| {
                *at == span && (*target == callee || callee.starts_with('@'))
            });
            found.extend(reached.filter_map(|(target, span)| calls.call(target, owner, *span)));
        }
        found.sort_by_key(|call| call.span.start);
        found
    }

    /// The role method that the call with the target `callee` at `span`
    /// resolved to.
    fn method_call(&self, callee: &str, span: SourceSpan) -> Option<Call> {
        let method = callee.rsplit("::").next().unwrap_or(callee);
        let fact = self
            .model
            .receiver_calls
            .iter()
            .find(|fact| fact.span == span && fact.callee == method)?;
        let target = match &fact.target {
            ReceiverCallTarget::Performed(type_name) | ReceiverCallTarget::Bound(type_name) => {
                Some(type_name.clone())
            }
            ReceiverCallTarget::Dynamic => None,
        };
        let role = self.role_types.get(&fact.role).and_then(|role| role.identity).map_or_else(
            || role_key(&fact.role).to_owned(),
            |identity| identity.canonical_key().to_owned(),
        );
        Some(Call {
            callee: Callee::Method { role, method: method.to_owned(), target },
            spelling: method.to_owned(),
            arguments: Vec::new(),
            span,
        })
    }

    /// The owners released by the exit lists, the explicit drops, the replaced
    /// values and the temporaries of the body `name` at `span`.
    fn releases_of(&self, name: &str, span: SourceSpan) -> Vec<Release> {
        let model = &self.model;
        let Some(record) = model.verb_cleanups.iter().find(|r| r.name == name && r.span == span)
        else {
            return Vec::new();
        };
        let returns = model.return_unwind_plans[record.returns.clone()].iter();
        let loops = model.loop_unwind_plans[record.loops.clone()].iter();
        let scopes = model.cleanup_plans[record.scopes.clone()]
            .iter()
            .chain(returns.flat_map(|plan| &plan.scopes))
            .chain(loops.flat_map(|plan| &plan.scopes));
        let mut indices = scopes
            .flat_map(|scope| &scope.actions)
            .filter_map(|action| match action {
                CleanupAction::DropBinding { binding_index }
                | CleanupAction::DropRemainingFields { binding_index, .. }
                | CleanupAction::DropPayloadField { binding_index, .. }
                | CleanupAction::ReleaseHeldValue { binding_index } => Some(*binding_index),
                CleanupAction::ResetArena { .. } | CleanupAction::EndBorrow { .. } => None,
            })
            .collect::<Vec<_>>();
        let dropped = model.explicit_drops[record.drops.clone()].iter();
        let replaced = model.replacement_drops[record.replacements.clone()].iter();
        indices.extend(dropped.chain(replaced).map(|drop| drop.binding_index));
        let mut releases =
            indices.into_iter().filter_map(|index| self.binding_release(index)).collect::<Vec<_>>();
        for place in &model.place_replacements[record.places.clone()] {
            if let Some(type_name) = self.replaced_type(&place.place) {
                releases.push(Release { type_name, span: place.span, binding: None });
            }
        }
        for temporary in &model.temporary_releases[record.temporaries.clone()] {
            let type_name = temporary.type_name.clone();
            releases.push(Release { type_name, span: temporary.span, binding: None });
        }
        releases
    }

    fn binding_release(&self, index: usize) -> Option<Release> {
        let binding = &self.model.bindings[index];
        let type_name = self.binding_type_names.get(&index)?.clone();
        let generated = self.generated_bindings.contains(&index);
        let name = (!generated).then(|| binding.name.clone());
        Some(Release { type_name, span: binding.span, binding: name })
    }

    /// The type of the value that an assignment to a field or an element releases.
    fn replaced_type(&self, place: &ReplacedPlace) -> Option<TypeName> {
        match place {
            ReplacedPlace::Field { owner_type, field, .. } => {
                let definition = self.struct_types.get(&owner_type.name)?;
                let field = definition.fields.iter().find(|one| &one.name == field)?;
                let substitution = TypeSubstitution::for_type(
                    &owner_type.name,
                    &definition.generic_parameters,
                    &owner_type.arguments,
                    owner_type.span,
                );
                let accepted = "a type that was accepted gives every type parameter its argument";
                Some(substitution.expect(accepted).apply(&field.ty))
            }
            ReplacedPlace::Element { element_type } => Some(element_type.clone()),
        }
    }

    /// Every struct and enum the unit declares or imports. A type the compiler
    /// declares itself has no identity; its parts are its type arguments.
    fn unit_types(&self) -> Vec<TypeShape> {
        let mut types = Vec::new();
        for definition in self.struct_types.values() {
            let Some(identity) = definition.identity else { continue };
            let owned = definition.fields.iter().filter(|field| {
                matches!(field.role, StructFieldRole::Value | StructFieldRole::Erg)
            });
            types.push(TypeShape {
                declaration: identity.canonical_key().to_owned(),
                parameters: definition.generic_parameters.clone(),
                parts: owned.map(|field| field.ty.clone()).collect(),
            });
        }
        for definition in self.enum_types.values() {
            let Some(identity) = definition.identity else { continue };
            let parts = definition.variants.iter().flat_map(|variant| match &variant.payload {
                EnumPayload::Unit => Vec::new(),
                EnumPayload::Tuple(types) => types.clone(),
                EnumPayload::Struct(fields) => {
                    fields.iter().map(|field| field.ty.clone()).collect::<Vec<_>>()
                }
            });
            types.push(TypeShape {
                declaration: identity.canonical_key().to_owned(),
                parameters: definition.generic_parameters.clone(),
                parts: parts.collect(),
            });
        }
        types.sort_by(|left, right| left.declaration.cmp(&right.declaration));
        types
    }
}

impl UnitCalls {
    /// The call of the call-graph node `callee` at `span` in the body of
    /// `owner`; `None` for one that reaches no body, such as an intrinsic.
    fn call(&self, callee: &str, owner: Option<&str>, span: SourceSpan) -> Option<Call> {
        let verb = callee.split_once('[').map_or(callee, |(verb, _)| verb);
        let (node, id) = match self.nodes.get(verb) {
            Some(id) => (verb, id),
            None => (callee, self.nodes.get(callee)?),
        };
        let key = (owner.map(str::to_owned), node.to_owned(), span.start, span.end);
        Some(Call {
            callee: Callee::Body(id.clone()),
            spelling: callee_name(node),
            arguments: self.arguments.get(&key).cloned().unwrap_or_default(),
            span,
        })
    }
}

/// What each verb and performed method that a body of `program` may call is,
/// by call-graph node.
fn unit_nodes(program: &Program) -> HashMap<String, BodyId> {
    let mut nodes = HashMap::new();
    for declaration in &program.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => {
                let generated = || BodyId::Generated(verb.name.clone());
                nodes.insert(verb.name.clone(), verb.identity.map_or_else(generated, BodyId::Verb));
            }
            TopLevelDecl::ExternalVerb(verb) => {
                let Some(identity) = verb.identity else { continue };
                nodes.entry(verb.name.clone()).or_insert(BodyId::Verb(identity));
            }
            TopLevelDecl::Perform(perform) if !perform.module_import => {
                for method in &perform.methods {
                    let node = performance_node(perform, &method.name);
                    nodes.insert(node, performed_id(perform, &method.name));
                }
            }
            _ => {}
        }
    }
    nodes
}

fn performed_id(perform: &PerformDecl, method: &str) -> BodyId {
    let role = perform
        .role_type
        .as_ref()
        .map_or_else(|| role_key(&perform.role_name).to_owned(), declaration_key);
    BodyId::Performed { role, target: identity_key(&perform.target), method: method.to_owned() }
}

/// The drop contract that `perform` is, if it is one.
fn drop_contract(perform: &PerformDecl) -> Option<DropContract> {
    perform.is_drop_contract().then(|| DropContract {
        target: identity_key(&perform.target),
        spelling: canonical_type_name(&perform.target),
        body: performed_id(perform, "drop"),
    })
}

/// The name of a call-graph node as the source writes it: a verb is its name,
/// a performed method `Type.method`.
fn callee_name(node: &str) -> String {
    match node.strip_prefix("perform::") {
        Some(rest) => {
            let mut parts = rest.rsplitn(3, "::");
            let method = parts.next().unwrap_or(rest);
            let target = parts.next().unwrap_or(rest);
            format!("{target}.{method}")
        }
        None => node.to_owned(),
    }
}
