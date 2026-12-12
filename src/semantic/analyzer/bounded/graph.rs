use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{Program, TopLevelDecl};
use crate::lexer::SourceSpan;

use super::super::errors::{SemanticError, SemanticErrorKind};
use super::Analyzer;
use super::call_edges::{CallContext, block_calls, role_key};
use super::call_names::CallNames;
use crate::semantic::program_facts::{declaration_key, identity_key};

pub(super) type CallGraph = BTreeMap<String, Vec<(String, SourceSpan)>>;

/// Whether the performance node `perform::Role::RoleKey::TargetKey::method` implements
/// `target`, which is `method` or `Role::method` (text after `@method::`).
fn performs_method(node: &str, target: &str) -> bool {
    match target.split_once("::") {
        Some((role, method)) => {
            node.starts_with(&format!("perform::{role}::"))
                && node.ends_with(&format!("::{method}"))
        }
        None => node.ends_with(&format!("::{target}")),
    }
}

impl Analyzer {
    /// REQ-EFF-0004, REQ-EFF-0005: the `meta bounded`, `meta stack_limit` and
    /// `meta realtime` contracts on the call graph of a program in which no
    /// call `name(self: ROLE x, ...)` names both a verb and a role method and
    /// no performed method makes such a call. Each call then has one target
    /// before types are resolved, so the graph is the one the program can take
    /// and the contracts are checked before the verbs are analysed.
    pub(in crate::semantic::analyzer) fn validate_call_graph_before_types(
        &self,
        program: &Program,
    ) -> Result<(), SemanticError> {
        let names = CallNames::new(program);
        if needs_resolved_types(program, &names) {
            return Ok(());
        }
        self.validate_call_graph(program, &names)
    }

    /// REQ-EFF-0004, REQ-EFF-0005, BUG-0162, BUG-0205: the same contracts on
    /// the call graph of every other program, once the verbs are analysed:
    /// each call has an edge to the verb or the role method it resolved to
    /// (REQ-TYPE-0012) and to nothing else.
    pub(in crate::semantic::analyzer) fn validate_call_graph_after_types(
        &self,
        program: &Program,
    ) -> Result<(), SemanticError> {
        let names = CallNames::resolved(
            program,
            &self.model.receiver_calls,
            &self.model.verb_receiver_calls,
        );
        if !needs_resolved_types(program, &names) {
            return Ok(());
        }
        self.validate_call_graph(program, &names)
    }

    /// A call that collides and that no analysis resolved keeps an edge to each
    /// candidate, and a diagnostic reached through it names both (BUG-0162).
    fn validate_call_graph(
        &self,
        program: &Program,
        names: &CallNames,
    ) -> Result<(), SemanticError> {
        self.validate_bounded_recursion_checked(program, names)
            .and_then(|()| self.validate_stack_limit_recursion_checked(program, names))
            .and_then(|()| self.validate_stack_limit_native_claims_checked(program, names))
            .and_then(|()| self.validate_stack_limit_dynamic_dispatch_checked(program, names))
            .and_then(|()| {
                validate_recursion_from(program, names, is_realtime, realtime_recursion_error)
            })
            .map_err(|error| names.name_candidates(error))
    }

    /// BUG-0162: a diagnostic reached through a call whose name collides
    /// names both candidates.
    pub(crate) fn validate_bounded_recursion(
        &self,
        program: &Program,
    ) -> Result<(), SemanticError> {
        let names = CallNames::new(program);
        self.validate_bounded_recursion_checked(program, &names)
            .map_err(|error| names.name_candidates(error))
    }

    fn validate_bounded_recursion_checked(
        &self,
        program: &Program,
        names: &CallNames,
    ) -> Result<(), SemanticError> {
        validate_recursion_from(program, names, is_bounded, recursion_error)
    }

    /// BUG-0162: a diagnostic reached through a call whose name collides
    /// names both candidates.
    pub(crate) fn validate_stack_limit_recursion(
        &self,
        program: &Program,
    ) -> Result<(), SemanticError> {
        let names = CallNames::new(program);
        self.validate_stack_limit_recursion_checked(program, &names)
            .map_err(|error| names.name_candidates(error))
    }

    fn validate_stack_limit_recursion_checked(
        &self,
        program: &Program,
        names: &CallNames,
    ) -> Result<(), SemanticError> {
        validate_recursion_from(program, names, is_stack_limited, stack_limit_recursion_error)
    }

    /// BUG-0162: a diagnostic reached through a call whose name collides
    /// names both candidates.
    pub(crate) fn validate_stack_limit_native_claims(
        &self,
        program: &Program,
    ) -> Result<(), SemanticError> {
        let names = CallNames::new(program);
        self.validate_stack_limit_native_claims_checked(program, &names)
            .map_err(|error| names.name_candidates(error))
    }

    fn validate_stack_limit_native_claims_checked(
        &self,
        program: &Program,
        names: &CallNames,
    ) -> Result<(), SemanticError> {
        let graph = call_graph(program, names);
        let (external_claims, imported_claims) = external_stack_claims(program);
        for root in stack_limit_roots(program) {
            visit_native_claims(
                &root,
                &graph,
                &external_claims,
                &imported_claims,
                &mut BTreeSet::new(),
            )?;
        }
        Ok(())
    }

    /// BUG-0162: a diagnostic reached through a call whose name collides
    /// names both candidates.
    pub(crate) fn validate_stack_limit_dynamic_dispatch(
        &self,
        program: &Program,
    ) -> Result<(), SemanticError> {
        let names = CallNames::new(program);
        self.validate_stack_limit_dynamic_dispatch_checked(program, &names)
            .map_err(|error| names.name_candidates(error))
    }

    fn validate_stack_limit_dynamic_dispatch_checked(
        &self,
        program: &Program,
        names: &CallNames,
    ) -> Result<(), SemanticError> {
        let graph = unresolved_call_graph(program, names);
        let performance_nodes =
            graph.keys().filter(|name| name.starts_with("perform::")).cloned().collect::<Vec<_>>();
        for root in stack_limit_roots(program) {
            visit_dynamic_targets(&root, &graph, &performance_nodes, &mut BTreeSet::new())?;
        }
        Ok(())
    }
}

fn is_bounded(metadata: &[crate::ast::MetaAttribute]) -> bool {
    metadata.iter().any(|attribute| matches!(attribute, crate::ast::MetaAttribute::Bounded(_)))
}

fn is_stack_limited(metadata: &[crate::ast::MetaAttribute]) -> bool {
    metadata.iter().any(|attribute| matches!(attribute, crate::ast::MetaAttribute::StackLimit(_)))
}

fn is_realtime(metadata: &[crate::ast::MetaAttribute]) -> bool {
    metadata.iter().any(|attribute| matches!(attribute, crate::ast::MetaAttribute::Realtime))
}

fn stack_limit_roots(program: &Program) -> Vec<String> {
    contract_roots(program, is_stack_limited)
}

/// The graph nodes of the verbs and the performed methods whose metadata
/// declares a contract, in declaration order.
fn contract_roots(
    program: &Program,
    declares: fn(&[crate::ast::MetaAttribute]) -> bool,
) -> Vec<String> {
    program
        .declarations
        .iter()
        .flat_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) if declares(&verb.metadata) => vec![verb.name.clone()],
            TopLevelDecl::Perform(perform) if !perform.module_import => perform
                .methods
                .iter()
                .filter(|method| declares(&method.metadata))
                .map(|method| performance_node(perform, &method.name))
                .collect(),
            _ => Vec::new(),
        })
        .collect()
}

/// A recursive call path reachable from a verb or a performed method that
/// declares the contract is refused with `error`.
fn validate_recursion_from(
    program: &Program,
    names: &CallNames,
    declares: fn(&[crate::ast::MetaAttribute]) -> bool,
    error: fn(SourceSpan) -> SemanticError,
) -> Result<(), SemanticError> {
    let graph = call_graph(program, names);
    let mut finished = BTreeSet::new();
    for root in contract_roots(program, declares) {
        visit_graph(&root, &graph, (&mut BTreeSet::new(), &mut finished), error)?;
    }
    Ok(())
}

/// REQ-EFF-0004, BUG-0205: whether the graph of `program` needs the resolved
/// types: a call `name(self: ROLE x, ...)` names both a verb and a role
/// method, or a performed method makes such a call, whose target only the
/// type of `x` tells.
fn needs_resolved_types(program: &Program, names: &CallNames) -> bool {
    names.has_collisions()
        || unresolved_call_graph(program, &CallNames::new(program))
            .values()
            .flatten()
            .any(|(callee, _)| callee.starts_with("perform::"))
}

fn external_stack_claims(program: &Program) -> (BTreeMap<String, bool>, BTreeMap<String, bool>) {
    let mut native = BTreeMap::new();
    let mut imported = BTreeMap::new();
    for declaration in &program.declarations {
        let TopLevelDecl::ExternalVerb(verb) = declaration else { continue };
        if verb.unsafe_boundary {
            native.insert(verb.name.clone(), is_stack_limited(&verb.metadata));
        } else if verb.module_import {
            imported.insert(verb.name.clone(), is_stack_limited(&verb.metadata));
        }
    }
    (native, imported)
}

fn visit_native_claims(
    name: &str,
    graph: &CallGraph,
    external_claims: &BTreeMap<String, bool>,
    imported_claims: &BTreeMap<String, bool>,
    visited: &mut BTreeSet<String>,
) -> Result<(), SemanticError> {
    if !visited.insert(name.to_owned()) {
        return Ok(());
    }
    for (callee, span) in graph.get(name).into_iter().flatten() {
        if external_claims.get(callee).is_some_and(|claimed| !claimed) {
            return Err(SemanticError {
                kind: SemanticErrorKind::MissingStackLimitClaim { callee: callee.clone() },
                span: *span,
            });
        }
        if imported_claims.get(callee).is_some_and(|claimed| !claimed) {
            return Err(SemanticError {
                kind: SemanticErrorKind::MissingImportedStackLimitClaim { callee: callee.clone() },
                span: *span,
            });
        }
        if graph.contains_key(callee) {
            visit_native_claims(callee, graph, external_claims, imported_claims, visited)?;
        }
    }
    Ok(())
}

pub(super) fn call_graph(program: &Program, names: &CallNames) -> CallGraph {
    resolve_method_edges(unresolved_call_graph(program, names))
}

pub(super) fn unresolved_call_graph(program: &Program, names: &CallNames) -> CallGraph {
    let mut graph = BTreeMap::new();
    for declaration in &program.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => {
                let context = CallContext::new(None, verb, names);
                graph.insert(verb.name.clone(), block_calls(&verb.body, &context));
            }
            TopLevelDecl::Perform(perform) if !perform.module_import => {
                for method in &perform.methods {
                    let node = performance_node(perform, &method.name);
                    let context = CallContext::new(Some(node_prefix(&node)), method, names);
                    graph.insert(node.clone(), block_calls(&method.body, &context));
                }
            }
            _ => {}
        }
    }
    resolve_performed_edges(graph)
}

/// REQ-EFF-0004, BUG-0205: a `@performed::Type::method` target, a call that
/// the analysis resolved to the method performed for `Type`, becomes the edge
/// to that performance node.
fn resolve_performed_edges(graph: CallGraph) -> CallGraph {
    let performance_nodes =
        graph.keys().filter(|name| name.starts_with("perform::")).cloned().collect::<Vec<_>>();
    graph
        .into_iter()
        .map(|(caller, calls)| {
            let calls = calls
                .into_iter()
                .flat_map(|(callee, span)| match callee.strip_prefix("@performed::") {
                    Some(target) => performance_nodes
                        .iter()
                        .filter(|node| node.ends_with(&format!("::{target}")))
                        .map(|node| (node.clone(), span))
                        .collect::<Vec<_>>(),
                    None => vec![(callee, span)],
                })
                .collect();
            (caller, calls)
        })
        .collect()
}

fn resolve_method_edges(graph: CallGraph) -> CallGraph {
    let performance_nodes =
        graph.keys().filter(|name| name.starts_with("perform::")).cloned().collect::<Vec<_>>();
    graph
        .into_iter()
        .map(|(caller, calls)| {
            let calls = calls
                .into_iter()
                .flat_map(|(callee, span)| {
                    if let Some(method) = callee.strip_prefix("@method::") {
                        performance_nodes
                            .iter()
                            .filter(|node| performs_method(node, method))
                            .cloned()
                            .map(|node| (node, span))
                            .collect::<Vec<_>>()
                    } else {
                        vec![(callee, span)]
                    }
                })
                .collect();
            (caller, calls)
        })
        .collect()
}

fn visit_dynamic_targets(
    name: &str,
    graph: &CallGraph,
    performance_nodes: &[String],
    visited: &mut BTreeSet<String>,
) -> Result<(), SemanticError> {
    if !visited.insert(name.to_owned()) {
        return Ok(());
    }
    for (callee, span) in graph.get(name).into_iter().flatten() {
        if let Some(method) = callee.strip_prefix("@method::")
            && !performance_nodes.iter().any(|node| performs_method(node, method))
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::OpenStackLimitDispatch {
                    method: method.rsplit("::").next().unwrap_or(method).to_owned(),
                },
                span: *span,
            });
        }
        if graph.contains_key(callee) {
            visit_dynamic_targets(callee, graph, performance_nodes, visited)?;
        }
    }
    Ok(())
}

/// The node of the method `method` that `perform` performs: one for each role and each type it is
/// performed for, by their identities, so `Row[Int]` and `Row[Buffer]` have nodes of their own
/// (REQ-TYPE-0041).
pub(super) fn performance_node(perform: &crate::ast::PerformDecl, method: &str) -> String {
    let role = role_key(&perform.role_name);
    let identity = performed_role_key(perform);
    format!("perform::{role}::{identity}::{}::{method}", identity_key(&perform.target))
}

/// The identity of the role that `perform` performs.
pub(super) fn performed_role_key(perform: &crate::ast::PerformDecl) -> String {
    let named = || role_key(&perform.role_name);
    perform.role_type.as_ref().map_or_else(named, declaration_key)
}

fn node_prefix(node: &str) -> &str {
    node.rsplit_once("::").map_or(node, |(prefix, _)| prefix)
}

/// Follows the calls of `name`, which `active` led to; what `finished` holds was followed
/// before and reaches no recursion.
fn visit_graph(
    name: &str,
    graph: &CallGraph,
    (active, finished): (&mut BTreeSet<String>, &mut BTreeSet<String>),
    recursion_error: fn(SourceSpan) -> SemanticError,
) -> Result<(), SemanticError> {
    if finished.contains(name) {
        return Ok(());
    }
    if !active.insert(name.to_owned()) {
        return Err(recursion_error(SourceSpan::new(0, 0)));
    }
    for (callee, span) in graph.get(name).into_iter().flatten() {
        if graph.contains_key(callee) {
            if active.contains(callee) {
                return Err(recursion_error(*span));
            }
            visit_graph(callee, graph, (&mut *active, &mut *finished), recursion_error)?;
        }
    }
    active.remove(name);
    finished.insert(name.to_owned());
    Ok(())
}

fn recursion_error(span: SourceSpan) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::BoundedBudgetExceeded {
            dimension: "max_call_depth".to_owned(),
            limit: 0,
            required: "recursive call path".to_owned(),
        },
        span,
    }
}

fn stack_limit_recursion_error(span: SourceSpan) -> SemanticError {
    SemanticError { kind: SemanticErrorKind::StackLimitRecursion, span }
}

/// REQ-EFF-0005, BUG-0206: a realtime verb or performed method reaches a
/// recursive call path, refused with the realtime recursion diagnostic.
fn realtime_recursion_error(span: SourceSpan) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::Realtime(super::super::errors::RealtimeError::UnboundedRecursion),
        span,
    }
}
