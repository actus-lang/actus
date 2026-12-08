//! REQ-CLEAN-0052, BUG-0208: a drop contract is the last action of its owner,
//! and an owner of the same type that ends inside that action starts it again
//! (ADR-0125). The check follows every release the contract starts: those of
//! its own body, of the verbs it reaches on the resolved call graph and of the
//! drop contracts of the values those releases end.

use std::collections::{HashMap, HashSet};

use crate::ast::{EnumPayload, Program, StructFieldRole, TopLevelDecl, TypeName};
use crate::lexer::SourceSpan;

use super::super::errors::{SemanticError, SemanticErrorKind};
use super::Analyzer;
use super::call_names::CallNames;
use super::graph::{CallGraph, call_graph, performance_node};
use crate::semantic::analyzer::canonical_type_name;
use crate::semantic::{CleanupAction, ReplacedPlace};

/// An owner that ends inside a body: its type, where the body creates or
/// receives it, and the binding that holds it, if a source binding does.
struct Release {
    type_name: TypeName,
    span: SourceSpan,
    binding: Option<String>,
}

/// What the search needs to know about the program.
struct Releases<'a> {
    graph: CallGraph,
    /// The owners that end in each body, by call-graph node.
    bodies: HashMap<String, Vec<Release>>,
    /// The node of the drop contract of each type that has one.
    contracts: HashMap<String, String>,
    analyzer: &'a Analyzer,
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
            contracts: contracts.iter().cloned().collect(),
            analyzer: self,
        };
        for (target, node) in &contracts {
            releases.check_contract(target, node)?;
        }
        Ok(())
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
    /// its type arguments, recursively (ADR-0125, "Cleanup of a value").
    fn release_walk(&self, type_name: &TypeName, walked: &mut HashSet<String>) {
        if !walked.insert(canonical_type_name(type_name)) {
            return;
        }
        for argument in &type_name.arguments {
            self.release_walk(argument, walked);
        }
        if let Some(definition) = self.struct_types.get(&type_name.name) {
            for field in &definition.fields {
                if matches!(field.role, StructFieldRole::Value | StructFieldRole::Erg) {
                    self.release_walk(&field.ty, walked);
                }
            }
        }
        let Some(definition) = self.enum_types.get(&type_name.name) else { return };
        for variant in &definition.variants {
            match &variant.payload {
                EnumPayload::Unit => {}
                EnumPayload::Tuple(types) => {
                    types.iter().for_each(|payload| self.release_walk(payload, walked));
                }
                EnumPayload::Struct(fields) => {
                    fields.iter().for_each(|field| self.release_walk(&field.ty, walked));
                }
            }
        }
    }
}

impl Releases<'_> {
    /// Rejects the contract `node` of `target` when one of its releases, a
    /// verb it calls or the contract of a value it releases ends a `target`.
    fn check_contract(&self, target: &str, node: &str) -> Result<(), SemanticError> {
        let error = |span, place: String| SemanticError {
            kind: SemanticErrorKind::ReenteredDropContract(target.to_owned(), place),
            span,
        };
        let mut visited = HashSet::from([node.to_owned()]);
        for release in self.bodies.get(node).into_iter().flatten() {
            let walked = self.walk(&release.type_name);
            if walked.contains(target) {
                return Err(error(release.span, holder_place(release, target)));
            }
            for (walked_type, contract) in self.contracts_of(&walked) {
                if self.reaches(contract, target, &mut visited) {
                    let place = format!("through the drop contract of `{walked_type}`");
                    return Err(error(release.span, place));
                }
            }
        }
        for (callee, span) in self.graph.get(node).into_iter().flatten() {
            if self.reaches(callee, target, &mut visited) {
                return Err(error(*span, format!("through `{}`", callee_name(callee))));
            }
        }
        Ok(())
    }

    /// Whether the body `node`, a verb it calls or the contract of a value it
    /// releases ends a value of `target`.
    fn reaches(&self, node: &str, target: &str, visited: &mut HashSet<String>) -> bool {
        if !visited.insert(node.to_owned()) {
            return false;
        }
        for release in self.bodies.get(node).into_iter().flatten() {
            let walked = self.walk(&release.type_name);
            if walked.contains(target) {
                return true;
            }
            let contracts = self.contracts_of(&walked);
            if contracts.into_iter().any(|(_, contract)| self.reaches(contract, target, visited)) {
                return true;
            }
        }
        let callees = self.graph.get(node).into_iter().flatten();
        callees.into_iter().any(|(callee, _)| self.reaches(callee, target, visited))
    }

    fn walk(&self, type_name: &TypeName) -> HashSet<String> {
        let mut walked = HashSet::new();
        self.analyzer.release_walk(type_name, &mut walked);
        walked
    }

    /// The drop contracts that the release of the `walked` types runs.
    fn contracts_of<'a>(&'a self, walked: &'a HashSet<String>) -> Vec<(&'a str, &'a str)> {
        let mut contracts = walked
            .iter()
            .filter_map(|walked_type| {
                self.contracts.get(walked_type).map(|node| (walked_type.as_str(), node.as_str()))
            })
            .collect::<Vec<_>>();
        contracts.sort_unstable();
        contracts
    }
}

/// The drop contracts the program performs, as (type, call-graph node), in
/// declaration order.
fn drop_contracts(program: &Program) -> Vec<(String, String)> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Perform(perform)
                if !perform.module_import
                    && perform.role_name.rsplit("::").next() == Some("Drop") =>
            {
                let node = performance_node(perform, "drop");
                Some((canonical_type_name(&perform.target), node))
            }
            _ => None,
        })
        .collect()
}

/// How the message names the owner `release` that holds a `target`.
fn holder_place(release: &Release, target: &str) -> String {
    let holder = canonical_type_name(&release.type_name);
    match (&release.binding, holder == target) {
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
