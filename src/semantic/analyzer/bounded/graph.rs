use std::collections::{HashMap, HashSet};

use crate::ast::{Program, TopLevelDecl};
use crate::lexer::SourceSpan;

use super::super::errors::{SemanticError, SemanticErrorKind};
use super::Analyzer;
use super::call_edges::{CallContext, block_calls, role_key};
use super::call_names::CallNames;

type CallGraph = HashMap<String, Vec<(String, SourceSpan)>>;

/// Whether the performance node `perform::Role::Target::method` implements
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
    /// REQ-EFF-0004: the `meta bounded` and `meta stack_limit` contracts on the
    /// call graph of a program in which no call `name(self: ROLE x, ...)` names
    /// both a verb and a role method. Each call then has one target before types
    /// are resolved, so the graph is the one the program can take and the
    /// contracts are checked before the verbs are analysed.
    pub(in crate::semantic::analyzer) fn validate_call_graph_before_types(
        &self,
        program: &Program,
    ) -> Result<(), SemanticError> {
        let names = CallNames::new(program);
        if names.has_collisions() {
            return Ok(());
        }
        self.validate_call_graph(program, &names)
    }

    /// REQ-EFF-0004, BUG-0162: the same contracts on the call graph of a
    /// program in which such a call names both, once the verbs are analysed:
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
        if !names.has_collisions() {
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
        let graph = call_graph(program, names);
        for declaration in &program.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) if is_bounded(&verb.metadata) => {
                    visit_graph(&verb.name, &graph, &mut HashSet::new(), recursion_error)?;
                }
                TopLevelDecl::Perform(perform) if !perform.module_import => {
                    for method in &perform.methods {
                        if is_bounded(&method.metadata) {
                            let node = performance_node(perform, &method.name);
                            visit_graph(&node, &graph, &mut HashSet::new(), recursion_error)?;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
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
        let graph = call_graph(program, names);
        for declaration in &program.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) if is_stack_limited(&verb.metadata) => {
                    visit_graph(
                        &verb.name,
                        &graph,
                        &mut HashSet::new(),
                        stack_limit_recursion_error,
                    )?;
                }
                TopLevelDecl::Perform(perform) if !perform.module_import => {
                    for method in &perform.methods {
                        if is_stack_limited(&method.metadata) {
                            let node = performance_node(perform, &method.name);
                            visit_graph(
                                &node,
                                &graph,
                                &mut HashSet::new(),
                                stack_limit_recursion_error,
                            )?;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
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
                &mut HashSet::new(),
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
            visit_dynamic_targets(&root, &graph, &performance_nodes, &mut HashSet::new())?;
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

fn stack_limit_roots(program: &Program) -> Vec<String> {
    program
        .declarations
        .iter()
        .flat_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) if is_stack_limited(&verb.metadata) => {
                vec![verb.name.clone()]
            }
            TopLevelDecl::Perform(perform) if !perform.module_import => perform
                .methods
                .iter()
                .filter(|method| is_stack_limited(&method.metadata))
                .map(|method| performance_node(perform, &method.name))
                .collect(),
            _ => Vec::new(),
        })
        .collect()
}

fn external_stack_claims(program: &Program) -> (HashMap<String, bool>, HashMap<String, bool>) {
    let mut native = HashMap::new();
    let mut imported = HashMap::new();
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
    external_claims: &HashMap<String, bool>,
    imported_claims: &HashMap<String, bool>,
    visited: &mut HashSet<String>,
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

/// The names that the verbs and performed methods of `program` call, as the call
/// graph of the recursion checks reads them: a plain callee is its spelling, a call
/// of a method of a role is a `@method::` target.
pub(crate) fn called_names(program: &Program) -> std::collections::BTreeSet<String> {
    let names = CallNames::new(program);
    unresolved_call_graph(program, &names)
        .into_values()
        .flatten()
        .map(|(callee, _)| callee)
        .collect()
}

fn call_graph(program: &Program, names: &CallNames) -> CallGraph {
    resolve_method_edges(unresolved_call_graph(program, names))
}

fn unresolved_call_graph(program: &Program, names: &CallNames) -> CallGraph {
    let mut graph = HashMap::new();
    for declaration in &program.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => {
                let context = CallContext::new(None, &verb.params, names);
                graph.insert(verb.name.clone(), block_calls(&verb.body, &context));
            }
            TopLevelDecl::Perform(perform) if !perform.module_import => {
                for method in &perform.methods {
                    let node = performance_node(perform, &method.name);
                    let context = CallContext::new(Some(node_prefix(&node)), &method.params, names);
                    graph.insert(node.clone(), block_calls(&method.body, &context));
                }
            }
            _ => {}
        }
    }
    graph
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
    visited: &mut HashSet<String>,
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

fn performance_node(perform: &crate::ast::PerformDecl, method: &str) -> String {
    format!("perform::{}::{}::{method}", role_key(&perform.role_name), perform.target.name)
}

fn node_prefix(node: &str) -> &str {
    node.rsplit_once("::").map_or(node, |(prefix, _)| prefix)
}

fn visit_graph(
    name: &str,
    graph: &CallGraph,
    active: &mut HashSet<String>,
    recursion_error: fn(SourceSpan) -> SemanticError,
) -> Result<(), SemanticError> {
    if !active.insert(name.to_owned()) {
        return Err(recursion_error(SourceSpan::new(0, 0)));
    }
    for (callee, span) in graph.get(name).into_iter().flatten() {
        if graph.contains_key(callee) {
            if active.contains(callee) {
                return Err(recursion_error(*span));
            }
            visit_graph(callee, graph, active, recursion_error)?;
        }
    }
    active.remove(name);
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
