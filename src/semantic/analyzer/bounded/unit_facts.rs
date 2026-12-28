//! REQ-MOD-0022: the facts of the unit under analysis that the checks of the
//! whole program read (ADR-0149).

use std::collections::BTreeMap;

use crate::ast::{
    DeclarationId, EnumPayload, Expr, GenericParam, MetaAttribute, Node, PerformDecl, Program,
    Repr, ReturnAccess, Role, RoleId, StructField, StructFieldRole, TopLevelDecl, TypeName,
    VerbDecl,
};
use crate::lexer::SourceSpan;

use super::Analyzer;
use super::call_names::CallNames;
use super::graph::{CallGraph, call_graph, performance_node, unresolved_call_graph};
use crate::semantic::program_facts::{
    Body, Call, Callee, DropContract, ForeignViewCheck, PathContract, Release, Storage, TypeShape,
    identity_key,
};
use crate::semantic::resolutions::{CallableId, MethodId};
use crate::semantic::types::canonical_type_name;
use crate::semantic::{
    CleanupAction, ReceiverCallTarget, ReplacedPlace, TypeSubstitution, UnitFacts, VerbBody,
};

/// The calls of a unit as its facts are built from them.
struct UnitCalls {
    /// The calls of each body, where a call of a role method is an edge to
    /// each performance of the unit that may answer it.
    graph: CallGraph,
    /// The same calls before the methods are resolved.
    unresolved: CallGraph,
    /// What each verb and performed method is, by call-graph node.
    nodes: BTreeMap<String, (CallableId, String)>,
    /// The type arguments of each call of a generic verb, by the body that makes
    /// the call, the declaration of the verb and the place of the call.
    arguments: BTreeMap<(CallableId, DeclarationId, usize, usize), Vec<TypeName>>,
}

/// The types and shapes of the structs and enums that a unit knows.
#[derive(Default)]
struct UnitTypes {
    shapes: Vec<TypeShape>,
    /// Those without type parameters, and where each is declared.
    declared: Vec<(TypeName, SourceSpan)>,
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
                    contracts.extend(self.drop_contract(perform));
                }
                _ => {}
            }
        }
        let types = self.unit_types();
        let outside = |(owner, _): &&(Option<String>, TypeName)| owner.is_none();
        let held = self.held_types.iter().filter(outside).map(|(_, held)| held.clone());
        let (held, declared) = (held.collect(), types.declared);
        let foreign = self.foreign_functions(program);
        UnitFacts { bodies, contracts, types: types.shapes, declared, held, foreign }
    }

    /// The C functions that `program` declares and that may give a view.
    /// REQ-VIEW-0116
    fn foreign_functions(&self, program: &Program) -> Vec<CallableId> {
        let functions = program.declarations.iter().filter_map(|declaration| match declaration {
            TopLevelDecl::ExternalVerb(verb) if !verb.module_import && verb.abi.is_some() => {
                let gives_view = self.may_give_view(verb.return_type.as_ref(), &[]);
                gives_view.then(|| CallableId::of_verb(verb.identity, None)).flatten()
            }
            _ => None,
        });
        functions.collect()
    }

    /// What of the body `name` at `span` depends on the foreign views of the program.
    fn foreign_view_checks_of(&self, name: &str, span: SourceSpan) -> Vec<ForeignViewCheck> {
        let checks = self.foreign_view_checks.borrow();
        let own = checks.iter().filter(|(body, _)| body.name == name && body.span == span);
        own.map(|(_, check)| check.clone()).collect()
    }

    fn unit_calls(&self, program: &Program) -> UnitCalls {
        let names = CallNames::resolved(
            program,
            &self.model.receiver_calls,
            &self.model.verb_receiver_calls,
        );
        UnitCalls {
            graph: call_graph(program, &names),
            unresolved: unresolved_call_graph(program, &names),
            nodes: self.unit_nodes(program),
            arguments: self.type_arguments_of_calls(program),
        }
    }

    /// The type arguments of each call of a generic verb that a body of `program` makes, as the
    /// record of the call has them.
    /// REQ-CG-0091
    fn type_arguments_of_calls(
        &self,
        program: &Program,
    ) -> BTreeMap<(CallableId, DeclarationId, usize, usize), Vec<TypeName>> {
        let mut given = BTreeMap::new();
        for owner in program.owners() {
            let Some((body, named)) = self.recording.kept_body(owner.id) else { continue };
            owner.for_each_node(|node| {
                let Node::Expression(call @ Expr::Call { .. }) = node else { return };
                let Some(CallableId::Verb { verb, type_arguments }) = named.verb_of(call.id())
                else {
                    return;
                };
                let span = call.span();
                let types = type_arguments.iter().map(|held| self.spelled(*held, span));
                let key = (body.clone(), *verb, span.start, span.end);
                given.insert(key, types.collect::<Vec<_>>());
            });
        }
        given
    }

    /// What each verb and performed method that a body of `program` may call is,
    /// by call-graph node, with its name as the source writes it: a verb is its
    /// name, a performed method `Type.method`.
    /// REQ-CG-0089
    fn unit_nodes(&self, program: &Program) -> BTreeMap<String, (CallableId, String)> {
        let mut nodes = BTreeMap::new();
        for declaration in &program.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) => {
                    let id = CallableId::of_verb(verb.identity, verb.instance.as_ref())
                        .expect("a verb with a body is a declaration of its module");
                    nodes.insert(verb.name.clone(), (id, verb.name.clone()));
                }
                TopLevelDecl::ExternalVerb(verb) => {
                    let id = CallableId::of_verb(verb.identity, verb.instance.as_ref());
                    let Some(id) = id else { continue };
                    nodes.entry(verb.name.clone()).or_insert((id, verb.name.clone()));
                }
                TopLevelDecl::Perform(perform) if !perform.module_import => {
                    for method in &perform.methods {
                        let node = performance_node(perform, &method.name);
                        let spelling = format!("{}.{}", perform.target.name, method.name);
                        nodes.insert(node, (self.performed_id(perform, &method.name), spelling));
                    }
                }
                _ => {}
            }
        }
        nodes
    }

    /// REQ-CG-0089: the method `method` that `perform`, which the analysis accepted, performs.
    fn performed_id(&self, perform: &PerformDecl, method: &str) -> CallableId {
        self.performer(&perform.target)
            .and_then(|target| CallableId::performed(perform, method, target))
            .expect("a performance that was accepted names a role and a type")
    }

    /// The drop contract that `perform` is, if it is one.
    fn drop_contract(&self, perform: &PerformDecl) -> Option<DropContract> {
        perform.is_drop_contract().then(|| DropContract {
            target: identity_key(&perform.target),
            spelling: canonical_type_name(&perform.target),
            body: self.performed_id(perform, "drop"),
        })
    }

    fn verb_body(&self, verb: &VerbDecl, calls: &UnitCalls) -> Body {
        let owner = (!verb.generic_parameters.is_empty()).then_some(verb.name.as_str());
        let returned = verb
            .return_type
            .as_ref()
            .filter(|returned| owner.is_some() && returned.access == ReturnAccess::Abs);
        let view = returned
            .map(|returned| TypeName { reference_role: Some(Role::Abs), ..returned.ty.clone() });
        Body {
            id: calls.nodes[&verb.name].0.clone(),
            spelling: None,
            path_contracts: path_contracts(&verb.metadata),
            parameters: verb.generic_parameters.clone(),
            owned: self.owned_places(verb),
            releases: self.releases_of(&verb.name, verb.span),
            calls: self.calls_of(&verb.name, verb, calls),
            held: self.held_by(owner).into_iter().chain(view).collect(),
            gives_view: self.may_give_view(verb.return_type.as_ref(), &verb.generic_parameters),
            foreign_view_checks: self.foreign_view_checks_of(&verb.name, verb.span),
        }
    }

    /// The places of the type parameters of `verb` whose participant it owns or lends with `ins`.
    /// REQ-OWN-0129
    fn owned_places(&self, verb: &VerbDecl) -> Vec<usize> {
        let is_owned = |parameter: &GenericParam| {
            self.owned_parameters.contains(&(verb.name.clone(), parameter.name.clone()))
        };
        let parameters = verb.generic_parameters.iter().enumerate();
        parameters.filter(|(_, one)| is_owned(one)).map(|(place, _)| place).collect()
    }

    fn performed_body(&self, perform: &PerformDecl, method: &VerbDecl, calls: &UnitCalls) -> Body {
        let node = performance_node(perform, &method.name);
        let target = canonical_type_name(&perform.target);
        let role = &perform.role_name;
        Body {
            id: calls.nodes[&node].0.clone(),
            spelling: Some(format!("`{target}`'s `{role}::{}`", method.name)),
            path_contracts: path_contracts(&method.metadata),
            parameters: Vec::new(),
            owned: Vec::new(),
            releases: self.releases_of(&method.name, method.span),
            calls: self.calls_of(&node, method, calls),
            held: Vec::new(),
            gives_view: self.may_give_view(method.return_type.as_ref(), &[]),
            foreign_view_checks: self.foreign_view_checks_of(&method.name, method.span),
        }
    }

    /// The calls of the body `node` of `verb`, in source order. A call of a role method also reaches the
    /// performances of other units that can answer it (REQ-CLEAN-0086).
    fn calls_of(&self, node: &str, verb: &VerbDecl, calls: &UnitCalls) -> Vec<Call> {
        let body = VerbBody { name: verb.name.clone(), span: verb.span };
        let of = |graph: &CallGraph| graph.get(node).cloned().unwrap_or_default();
        let resolved = of(&calls.graph);
        let mut found = Vec::new();
        for (callee, span) in of(&calls.unresolved) {
            if let Some(call) = self.method_call(&body, &callee, span) {
                found.push(call);
                continue;
            }
            // What a call that no analysis resolved can reach.
            let reached = resolved.iter().filter(|(target, at)| {
                *at == span && (*target == callee || callee.starts_with('@'))
            });
            found.extend(
                reached
                    .filter_map(|(target, span)| calls.call(target, &calls.nodes[node].0, *span)),
            );
        }
        found.sort_by_key(|call| call.span.start);
        found
    }

    /// The role method that the call with the target `callee` at `span` of `body` resolved to.
    /// Two instances of a generic verb make the same call in two bodies.
    ///
    /// REQ-TYPE-0041
    fn method_call(&self, body: &VerbBody, callee: &str, span: SourceSpan) -> Option<Call> {
        let method = callee.rsplit("::").next().unwrap_or(callee);
        let fact = self
            .model
            .receiver_calls
            .iter()
            .find(|fact| fact.body == *body && fact.span == span && fact.callee == method)?;
        let target = match &fact.target {
            ReceiverCallTarget::Performed(type_name) | ReceiverCallTarget::Bound(type_name) => {
                Some(type_name.clone())
            }
            ReceiverCallTarget::Dynamic => None,
        };
        let role = RoleId::of_language(&fact.role)
            .or_else(|| self.role_types.get(&fact.role)?.identity.and_then(RoleId::declared))
            .expect("a role method that the analysis resolved is one of a declared role");
        let method = MethodId { role, name: method.to_owned() };
        Some(Call {
            spelling: method.name.clone(),
            callee: Callee::Method { method, target },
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
        let held = self.model.held_boxes.iter().find(|held| held.binding_index == index);
        let type_name = match held {
            Some(held) => held.type_name.clone(),
            None => self.binding_type_names.get(&index)?.clone(),
        };
        let generated = self.binding_is_generated(index);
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

    /// The types that the generic verb `owner` writes or makes.
    fn held_by(&self, owner: Option<&str>) -> Vec<TypeName> {
        let held =
            self.held_types.iter().filter(|(verb, _)| owner.is_some() && verb.as_deref() == owner);
        held.map(|(_, type_name)| type_name.clone()).collect()
    }

    /// Every struct and enum the unit declares or imports. A type the compiler
    /// declares itself has no identity; its parts are its type arguments.
    fn unit_types(&self) -> UnitTypes {
        let mut types = UnitTypes::default();
        for definition in self.struct_types.values() {
            let Some(identity) = definition.identity else { continue };
            let stored = |field: &StructField| match field.role {
                StructFieldRole::Value | StructFieldRole::Erg => field.ty.clone(),
                StructFieldRole::Abs | StructFieldRole::Ins => {
                    TypeName { reference_role: Some(Role::Abs), ..field.ty.clone() }
                }
            };
            let owned = definition.fields.iter().filter(|field| {
                matches!(field.role, StructFieldRole::Value | StructFieldRole::Erg)
            });
            let parts = owned.map(|field| field.ty.clone()).collect();
            let repr = definition.repr();
            let storage = Storage::Fields {
                parts: definition.fields.iter().map(stored).collect(),
                packed: repr.is_some_and(Repr::is_packed),
                alignment: repr.and_then(Repr::alignment).unwrap_or(1),
            };
            let parameters = definition.generic_parameters.clone();
            types.add((identity, &definition.name, definition.span), parameters, parts, storage);
        }
        for definition in self.enum_types.values() {
            let Some(identity) = definition.identity else { continue };
            let payloads = definition.variants.iter().map(|variant| match &variant.payload {
                EnumPayload::Unit => Vec::new(),
                EnumPayload::Tuple(types) => types.clone(),
                EnumPayload::Struct(fields) => {
                    fields.iter().map(|field| field.ty.clone()).collect::<Vec<_>>()
                }
            });
            let payloads = payloads.collect::<Vec<_>>();
            let parameters = definition.generic_parameters.clone();
            let named = (identity, definition.name.as_str(), definition.span);
            types.add(named, parameters, payloads.concat(), Storage::Variants(payloads));
        }
        for definition in self.pack_types.values() {
            let Some(identity) = definition.identity else { continue };
            let parts = vec![definition.storage.type_name().clone()];
            let storage = Storage::Fields { parts, packed: false, alignment: 1 };
            let named = (identity, definition.name.as_str(), definition.span);
            types.add(named, Vec::new(), Vec::new(), storage);
        }
        types.shapes.sort_by(|left, right| left.declaration.cmp(&right.declaration));
        types.declared.sort_by_key(|(_, span)| span.start);
        types
    }
}

impl UnitTypes {
    fn add(
        &mut self,
        (identity, name, span): (DeclarationId, &str, SourceSpan),
        parameters: Vec<GenericParam>,
        parts: Vec<TypeName>,
        storage: Storage,
    ) {
        if parameters.is_empty() {
            let type_name = TypeName::resolved_id(identity, name, Vec::new(), None, span);
            self.declared.push((type_name, span));
        }
        let declaration = identity.canonical_key().to_owned();
        self.shapes.push(TypeShape { declaration, parameters, parts, storage });
    }
}

impl UnitCalls {
    /// The call of the call-graph node `callee` at `span` in the body
    /// `caller`; `None` for one that reaches no body, such as an intrinsic.
    fn call(&self, callee: &str, caller: &CallableId, span: SourceSpan) -> Option<Call> {
        let verb = callee.split_once('[').map_or(callee, |(verb, _)| verb);
        let (id, spelling) = self.nodes.get(verb).or_else(|| self.nodes.get(callee))?;
        let given = match id {
            CallableId::Verb { verb, .. } => {
                self.arguments.get(&(caller.clone(), *verb, span.start, span.end))
            }
            CallableId::Performed { .. } => None,
        };
        Some(Call {
            callee: Callee::Body(id.clone()),
            spelling: spelling.clone(),
            arguments: given.cloned().unwrap_or_default(),
            span,
        })
    }
}

/// The contracts among `metadata` that no path of calls may return to.
fn path_contracts(metadata: &[MetaAttribute]) -> Vec<PathContract> {
    let contracts = metadata.iter().filter_map(|attribute| match attribute {
        MetaAttribute::Bounded(_) => Some(PathContract::Bounded),
        MetaAttribute::StackLimit(_) => Some(PathContract::StackLimit),
        MetaAttribute::Realtime => Some(PathContract::Realtime),
        _ => None,
    });
    contracts.collect()
}
