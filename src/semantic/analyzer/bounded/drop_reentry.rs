//! REQ-CLEAN-0052, BUG-0208: a drop contract is the last action of its owner,
//! and an owner of the same type that ends inside that action starts it again
//! (ADR-0125). The check follows every release the contract starts: those of
//! its own body, of the verbs it reaches on the resolved call graph and of the
//! drop contracts of the values those releases end. A generic verb is entered
//! with the type arguments of the call that reaches it (BUG-0229).

use std::collections::{HashMap, HashSet};

use crate::ast::{
    DeclarationId, EnumPayload, GenericParam, Program, Role, StructFieldRole, TopLevelDecl,
    TypeName,
};
use crate::lexer::SourceSpan;

use super::super::errors::{SemanticError, SemanticErrorKind};
use super::Analyzer;
use super::call_names::CallNames;
use super::graph::{CallGraph, call_graph, performance_node};
use crate::semantic::analyzer::canonical_type_name;
use crate::semantic::{CleanupAction, ReplacedPlace, TypeSubstitution};

/// An owner that ends inside a body: its type, where the body creates or
/// receives it, and the binding that holds it, if a source binding does.
struct Release {
    type_name: TypeName,
    span: SourceSpan,
    binding: Option<String>,
}

/// The type arguments of each call of a generic verb, by the generic verb
/// whose body makes the call (none outside one), the callee and the call span.
type GenericCalls = HashMap<(Option<String>, String, usize, usize), Vec<TypeName>>;

/// What the search needs to know about the program.
struct Releases<'a> {
    graph: CallGraph,
    /// The owners that end in each body, by call-graph node.
    bodies: HashMap<String, Vec<Release>>,
    /// The node of the drop contract of each type that has one, by identity key.
    contracts: HashMap<String, String>,
    /// The type parameters of each generic verb, by call-graph node.
    generics: HashMap<String, Vec<GenericParam>>,
    calls: GenericCalls,
    analyzer: &'a Analyzer,
}

/// The bodies one search for a contract has entered, by node and type
/// arguments, and how many times each node is entered on the current path.
struct Search {
    entered: HashSet<String>,
    active: HashMap<String, usize>,
}

impl Search {
    fn starting_at(start: &Frame) -> Self {
        Self { entered: HashSet::from([start.key()]), active: HashMap::new() }
    }
}

/// A body the search enters: its call-graph node and, for a generic verb, the
/// type arguments of the call that entered it and their substitution.
struct Frame {
    node: String,
    arguments: Vec<TypeName>,
    substitution: Option<TypeSubstitution>,
}

impl Frame {
    fn plain(node: &str) -> Self {
        Self { node: node.to_owned(), arguments: Vec::new(), substitution: None }
    }

    /// The node with its type arguments: a generic verb entered with other
    /// arguments is another body to search.
    fn key(&self) -> String {
        let arguments = self.arguments.iter().map(identity_key).collect::<Vec<_>>();
        format!("{}[{}]", self.node, arguments.join(","))
    }
}

impl Analyzer {
    /// REQ-CLEAN-0052, BUG-0208: rejects a drop contract whose releases run the
    /// same contract again, with `E1157` at the place in the contract that
    /// creates or receives the owner.
    pub(in crate::semantic::analyzer) fn validate_drop_contract_reentry(
        &self,
        program: &Program,
    ) -> Result<(), SemanticError> {
        let contracts = drop_contracts(program);
        if contracts.is_empty() {
            return Ok(());
        }
        let names = CallNames::resolved(
            program,
            &self.model.receiver_calls,
            &self.model.verb_receiver_calls,
        );
        let releases = Releases {
            graph: call_graph(program, &names),
            bodies: self.body_releases(program),
            contracts: contracts
                .iter()
                .map(|contract| (contract.key.clone(), contract.node.clone()))
                .collect(),
            generics: generic_verbs(program),
            calls: self.generic_calls(),
            analyzer: self,
        };
        for contract in &contracts {
            releases.check_contract(contract)?;
        }
        Ok(())
    }

    /// REQ-CLEAN-0052, BUG-0229: the type arguments of every call of a generic
    /// verb that the analysis resolved.
    fn generic_calls(&self) -> GenericCalls {
        self.generic_instances
            .instances()
            .map(|instance| {
                let span = instance.call_span;
                let key = (instance.caller.clone(), instance.name.clone(), span.start, span.end);
                (key, instance.arguments.clone())
            })
            .collect()
    }

    /// The owners that end in each verb and performed method of `program`.
    fn body_releases(&self, program: &Program) -> HashMap<String, Vec<Release>> {
        let mut bodies = HashMap::new();
        for declaration in &program.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) => {
                    bodies.insert(verb.name.clone(), self.releases_of(&verb.name, verb.span));
                }
                TopLevelDecl::Perform(perform) if !perform.module_import => {
                    for method in &perform.methods {
                        let node = performance_node(perform, &method.name);
                        bodies.insert(node, self.releases_of(&method.name, method.span));
                    }
                }
                _ => {}
            }
        }
        bodies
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
        let generated = binding.name.starts_with("__actus_generated_");
        let name = (!generated).then(|| binding.name.clone());
        Some(Release { type_name, span: binding.span, binding: name })
    }

    /// The type of the value that an assignment to a field or an element releases.
    fn replaced_type(&self, place: &ReplacedPlace) -> Option<TypeName> {
        match place {
            ReplacedPlace::Field { owner_type, field, .. } => self
                .struct_types
                .get(&owner_type.name)?
                .fields
                .iter()
                .find(|candidate| &candidate.name == field)
                .map(|candidate| candidate.ty.clone()),
            ReplacedPlace::Element { element_type } => Some(element_type.clone()),
        }
    }

    /// The types whose values the release of a value of `type_name` ends: the
    /// value, its owned fields, the payloads of its variants, its elements and
    /// its type arguments, recursively (ADR-0125, "Cleanup of a value"), by
    /// identity key, each with the spelling a message shows. The fields and
    /// payloads are read with the type's own arguments in place of its
    /// parameters, and a type parameter names no declaration, so a parameter
    /// spelled like a program type is never taken for it (ADR-0108, BUG-0223).
    fn release_walk(&self, type_name: &TypeName, walked: &mut HashMap<String, String>) {
        if walked.insert(identity_key(type_name), canonical_type_name(type_name)).is_some() {
            return;
        }
        for argument in &type_name.arguments {
            self.release_walk(argument, walked);
        }
        let declared = match type_name.resolved {
            Some(_) => self.normalize_imported_type_name(type_name).name,
            None => type_name.name.clone(),
        };
        // The definition is the one the type names only when their identities
        // agree: a type parameter spelled like a program type names none.
        let names = |identity: Option<DeclarationId>| match (identity, type_name.resolved) {
            (Some(declaration), Some(named)) => declaration == named,
            _ => true,
        };
        let structure = self.struct_types.get(&declared).filter(|found| names(found.identity));
        if let Some(definition) = structure {
            let substitution = argument_substitution(&definition.generic_parameters, type_name);
            for field in &definition.fields {
                if matches!(field.role, StructFieldRole::Value | StructFieldRole::Erg) {
                    self.release_walk(&substituted(substitution.as_ref(), &field.ty), walked);
                }
            }
        }
        let enumeration = self.enum_types.get(&declared).filter(|found| names(found.identity));
        let Some(definition) = enumeration else { return };
        let substitution = argument_substitution(&definition.generic_parameters, type_name);
        for variant in &definition.variants {
            let payloads: Vec<&TypeName> = match &variant.payload {
                EnumPayload::Unit => Vec::new(),
                EnumPayload::Tuple(types) => types.iter().collect(),
                EnumPayload::Struct(fields) => fields.iter().map(|field| &field.ty).collect(),
            };
            for payload in payloads {
                self.release_walk(&substituted(substitution.as_ref(), payload), walked);
            }
        }
    }
}

/// The substitution of the arguments of `type_name` for the `parameters` of
/// its declaration; `None` when they do not pair up.
fn argument_substitution(
    parameters: &[GenericParam],
    type_name: &TypeName,
) -> Option<TypeSubstitution> {
    TypeSubstitution::for_type(&type_name.name, parameters, &type_name.arguments, type_name.span)
        .ok()
}

/// The type parameters of each generic verb of `program`, by name.
fn generic_verbs(program: &Program) -> HashMap<String, Vec<GenericParam>> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) if !verb.generic_parameters.is_empty() => {
                Some((verb.name.clone(), verb.generic_parameters.clone()))
            }
            _ => None,
        })
        .collect()
}

fn substituted(substitution: Option<&TypeSubstitution>, type_name: &TypeName) -> TypeName {
    substitution.map_or_else(|| type_name.clone(), |substitution| substitution.apply(type_name))
}

/// REQ-CLEAN-0052, BUG-0223: the key under which the check compares types: the
/// declaration each part names, by its canonical identity (ADR-0108, ADR-0141),
/// with its reference role and its arguments. Two spellings of one declaration
/// share a key, and two declarations that share a spelling do not.
fn identity_key(type_name: &TypeName) -> String {
    let role = match type_name.reference_role {
        None => "",
        Some(Role::Abs) => "abs ",
        Some(Role::Ins) => "ins ",
        Some(Role::Erg) => "erg ",
        Some(Role::Dat) => "dat ",
    };
    let head = type_name
        .resolved
        .map_or_else(|| type_name.name.clone(), |identity| identity.canonical_key().to_owned());
    if type_name.arguments.is_empty() {
        return format!("{role}{head}");
    }
    let arguments = type_name.arguments.iter().map(identity_key).collect::<Vec<_>>();
    format!("{role}{head}[{}]", arguments.join(","))
}

impl Releases<'_> {
    /// Rejects the drop contract `contract` when one of its releases, a verb
    /// it calls or the contract of a value it releases ends a value of its type.
    fn check_contract(&self, contract: &DropContract) -> Result<(), SemanticError> {
        let (target, node) = (contract.key.as_str(), contract.node.as_str());
        let error = |span, place: String| SemanticError {
            kind: SemanticErrorKind::ReenteredDropContract(contract.spelling.clone(), place),
            span,
        };
        let start = Frame::plain(node);
        let mut visited = Search::starting_at(&start);
        for release in self.bodies.get(node).into_iter().flatten() {
            let walked = self.walk(&release.type_name);
            if walked.contains_key(target) {
                return Err(error(release.span, holder_place(release, target)));
            }
            for (walked_type, contract) in self.contracts_of(&walked) {
                if self.reaches(Frame::plain(contract), target, &mut visited) {
                    let place = format!("through the drop contract of `{walked_type}`");
                    return Err(error(release.span, place));
                }
            }
        }
        for (callee, span) in self.callees(&start) {
            let name = callee_name(&callee.node);
            if self.reaches(callee, target, &mut visited) {
                return Err(error(span, format!("through `{name}`")));
            }
        }
        Ok(())
    }

    /// Whether the body of `frame`, a verb it calls or the contract of a value
    /// it releases ends a value of `target`. A generic verb that calls itself
    /// with other type arguments (`grow[Box[T]]` inside `grow[T]`) is entered
    /// once more from inside itself and no further: each further round
    /// releases the types of the round before it wrapped in the same
    /// declarations, so it ends no declaration that two rounds do not.
    fn reaches(&self, frame: Frame, target: &str, visited: &mut Search) -> bool {
        let rounds = visited.active.get(&frame.node).copied().unwrap_or(0);
        if rounds >= 2 || !visited.entered.insert(frame.key()) {
            return false;
        }
        visited.active.insert(frame.node.clone(), rounds + 1);
        let found = self.body_reaches(&frame, target, visited);
        visited.active.insert(frame.node.clone(), rounds);
        found
    }

    /// Whether a release of the body of `frame`, the contract of a value it
    /// releases or a verb it calls ends a value of `target`.
    fn body_reaches(&self, frame: &Frame, target: &str, visited: &mut Search) -> bool {
        for release in self.bodies.get(&frame.node).into_iter().flatten() {
            let walked = self.walk(&substituted(frame.substitution.as_ref(), &release.type_name));
            if walked.contains_key(target) {
                return true;
            }
            let contracts = self.contracts_of(&walked);
            if contracts
                .into_iter()
                .any(|(_, contract)| self.reaches(Frame::plain(contract), target, visited))
            {
                return true;
            }
        }
        let callees = self.callees(frame);
        callees.into_iter().any(|(callee, _)| self.reaches(callee, target, visited))
    }

    /// The bodies that `frame` calls, each with the place of the call.
    fn callees(&self, frame: &Frame) -> Vec<(Frame, SourceSpan)> {
        let calls = self.graph.get(&frame.node).into_iter().flatten();
        calls.map(|(callee, span)| (self.entered(frame, callee, *span), *span)).collect()
    }

    /// REQ-CLEAN-0052, BUG-0229: the body of `callee`, called at `span` from
    /// `frame`. A generic verb, also one called with its type arguments written
    /// (`consume[Node](...)`), is entered with the type arguments of the call,
    /// read in the substitution of `frame`, so that a `dat` parameter of type
    /// `T` called with `T` as the contract's type ends an owner of that type;
    /// any other body is entered as it is.
    fn entered(&self, frame: &Frame, callee: &str, span: SourceSpan) -> Frame {
        let callee = match callee.split_once('[') {
            Some((verb, _)) if self.generics.contains_key(verb) => verb,
            _ => callee,
        };
        let owner = self.generics.contains_key(&frame.node).then(|| frame.node.clone());
        let key = (owner, callee.to_owned(), span.start, span.end);
        let (Some(parameters), Some(arguments)) = (self.generics.get(callee), self.calls.get(&key))
        else {
            return Frame::plain(callee);
        };
        let arguments = arguments
            .iter()
            .map(|argument| substituted(frame.substitution.as_ref(), argument))
            .collect::<Vec<_>>();
        let substitution = TypeSubstitution::for_type(callee, parameters, &arguments, span).ok();
        Frame { node: callee.to_owned(), arguments, substitution }
    }

    fn walk(&self, type_name: &TypeName) -> HashMap<String, String> {
        let mut walked = HashMap::new();
        self.analyzer.release_walk(type_name, &mut walked);
        walked
    }

    /// The drop contracts that the release of the `walked` types runs, as
    /// (spelling, call-graph node).
    fn contracts_of<'a>(&'a self, walked: &'a HashMap<String, String>) -> Vec<(&'a str, &'a str)> {
        let mut contracts = walked
            .iter()
            .filter_map(|(key, spelling)| {
                self.contracts.get(key).map(|node| (spelling.as_str(), node.as_str()))
            })
            .collect::<Vec<_>>();
        contracts.sort_unstable();
        contracts
    }
}

/// A drop contract the program performs: the identity key and the spelling of
/// its type, and its call-graph node.
struct DropContract {
    key: String,
    spelling: String,
    node: String,
}

/// The drop contracts the program performs, in declaration order.
fn drop_contracts(program: &Program) -> Vec<DropContract> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Perform(perform)
                if !perform.module_import
                    && perform.role_name.rsplit("::").next() == Some("Drop") =>
            {
                Some(DropContract {
                    key: identity_key(&perform.target),
                    spelling: canonical_type_name(&perform.target),
                    node: performance_node(perform, "drop"),
                })
            }
            _ => None,
        })
        .collect()
}

/// How the message names the owner `release` that holds a value of the type
/// whose identity key is `target`.
fn holder_place(release: &Release, target: &str) -> String {
    let holder = canonical_type_name(&release.type_name);
    match (&release.binding, identity_key(&release.type_name) == target) {
        (Some(name), true) => format!("in `{name}`"),
        (Some(name), false) => format!("inside `{name}`, a `{holder}`"),
        (None, true) => "in a value that no binding receives".to_owned(),
        (None, false) => format!("inside a `{holder}` that no binding receives"),
    }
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
