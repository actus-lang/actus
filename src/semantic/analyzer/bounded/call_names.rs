use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use crate::ast::{Program, TopLevelDecl};
use crate::lexer::SourceSpan;

use super::super::super::errors::{SemanticError, SemanticErrorKind};
use super::super::super::model::{
    ReceiverCallFact, ReceiverCallTarget, VerbBody, VerbReceiverCall,
};
use super::call_edges::role_key;
use crate::semantic::program_facts::identity_key;

/// A call `name(self: ROLE x, ...)` whose name is both a verb that takes `self`
/// and a role method: the graph holds both of its targets.
pub(super) struct CollisionNote {
    span: SourceSpan,
    verb: String,
    role_methods: Vec<String>,
}

/// The names of the program that decide what a call `name(self: ROLE x, ...)`
/// can reach, and the collisions the walk of the call graph met.
pub(super) struct CallNames {
    /// The verbs whose first parameter is `self` and that no role method
    /// shares a name with: a call of one of them is an ordinary call.
    pub(super) self_verbs: BTreeSet<String>,
    /// Verbs whose first parameter is `self` that are also role methods: the
    /// name of the verb to the `Role::name` of each role method.
    collisions: HashMap<String, Vec<String>>,
    /// What each call `name(self: ROLE x, ...)` resolved to, by the body that
    /// makes it, its span and its name (REQ-TYPE-0012, REQ-TYPE-0041); empty
    /// before types are resolved.
    resolved: HashMap<(VerbBody, usize, usize, String), ResolvedTarget>,
    notes: RefCell<Vec<CollisionNote>>,
}

/// What the analysis resolved a call `name(self: ROLE x, ...)` to.
#[derive(PartialEq)]
enum ResolvedTarget {
    Verb,
    /// The method of a `perform` for the type of this identity.
    Performed(String),
    /// The method of the role that bounds a generic or `dynamic` receiver.
    Dispatched,
}

impl CallNames {
    /// The names before types are resolved: a call whose name collides may
    /// take the verb or the role method.
    pub(super) fn new(program: &Program) -> Self {
        let mut self_verbs = BTreeSet::new();
        let mut collisions = HashMap::new();
        for name in self_verb_names(program) {
            let owners = role_method_owners(program, &name);
            if owners.is_empty() {
                self_verbs.insert(name);
            } else {
                collisions.insert(name, owners);
            }
        }
        Self { self_verbs, collisions, resolved: HashMap::new(), notes: RefCell::new(Vec::new()) }
    }

    /// REQ-EFF-0004: the names once types are resolved, with the target that
    /// each call `name(self: ROLE x, ...)` took.
    pub(super) fn resolved(
        program: &Program,
        role_method_calls: &[ReceiverCallFact],
        verb_calls: &[VerbReceiverCall],
    ) -> Self {
        let role_methods = role_method_calls.iter().map(|fact| {
            let target = match &fact.target {
                ReceiverCallTarget::Performed(type_name) => {
                    ResolvedTarget::Performed(identity_key(type_name))
                }
                ReceiverCallTarget::Bound(_) | ReceiverCallTarget::Dynamic => {
                    ResolvedTarget::Dispatched
                }
            };
            ((&fact.body, fact.span, &fact.callee), target)
        });
        let verbs = verb_calls
            .iter()
            .map(|call| ((&call.body, call.span, &call.callee), ResolvedTarget::Verb));
        let resolved = verbs
            .chain(role_methods)
            .map(|((body, span, callee), target)| {
                ((body.clone(), span.start, span.end, callee.clone()), target)
            })
            .collect();
        Self { resolved, ..Self::new(program) }
    }

    /// Whether a call `name(self: ROLE x, ...)` can name both a verb and a
    /// role method, so that only the resolved types tell which one it takes.
    pub(super) fn has_collisions(&self) -> bool {
        !self.collisions.is_empty()
    }

    /// A call of `callee` at `span` whose name collides and that no analysis
    /// resolved (before types are known) may take the verb or a role method,
    /// and the graph holds an edge to each.
    pub(super) fn takes_either(&self, body: &VerbBody, callee: &str, span: SourceSpan) -> bool {
        self.collisions.contains_key(callee) && self.target(body, callee, span).is_none()
    }

    /// REQ-EFF-0004: the call of `callee` at `span` whose name collides
    /// resolved to the verb and not to a role method, so it is an ordinary
    /// call.
    pub(super) fn takes_verb(&self, body: &VerbBody, callee: &str, span: SourceSpan) -> bool {
        self.collisions.contains_key(callee)
            && self.target(body, callee, span) == Some(&ResolvedTarget::Verb)
    }

    /// REQ-EFF-0004, BUG-0205: the type whose performed method a call
    /// `name(self: ROLE x, ...)` resolved to, by its identity;
    /// `None` when the call took a verb or a role method of a generic or
    /// `dynamic` receiver, or when no analysis resolved it.
    pub(super) fn performed_type(
        &self,
        body: &VerbBody,
        callee: &str,
        span: SourceSpan,
    ) -> Option<&str> {
        match self.target(body, callee, span) {
            Some(ResolvedTarget::Performed(type_name)) => Some(type_name),
            _ => None,
        }
    }

    /// Whether an analysis resolved the call of `callee` at `span`.
    pub(super) fn is_resolved(&self, body: &VerbBody, callee: &str, span: SourceSpan) -> bool {
        self.target(body, callee, span).is_some()
    }

    fn target(&self, body: &VerbBody, callee: &str, span: SourceSpan) -> Option<&ResolvedTarget> {
        self.resolved.get(&(body.clone(), span.start, span.end, callee.to_owned()))
    }

    /// BUG-0162: remembers that the call at `span` may take the verb or a role
    /// method, so a diagnostic reached through it names both.
    pub(super) fn note_collision(&self, callee: &str, span: SourceSpan) {
        let Some(role_methods) = self.collisions.get(callee) else { return };
        self.notes.borrow_mut().push(CollisionNote {
            span,
            verb: callee.to_owned(),
            role_methods: role_methods.clone(),
        });
    }

    /// BUG-0162: the diagnostic of a call-graph check, naming both candidates
    /// when it is reported through a call whose name collides.
    pub(super) fn name_candidates(&self, error: SemanticError) -> SemanticError {
        let notes = self.notes.borrow();
        let Some(note) = notes.iter().find(|note| note.span == error.span) else { return error };
        SemanticError {
            span: error.span,
            kind: SemanticErrorKind::CollidingReceiverCall {
                cause: Box::new(error.kind),
                verb: note.verb.clone(),
                role_methods: note.role_methods.clone(),
            },
        }
    }
}

/// The names of the plain and external verbs whose first parameter is `self`.
fn self_verb_names(program: &Program) -> BTreeSet<String> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) => Some((&verb.name, &verb.params)),
            TopLevelDecl::ExternalVerb(verb) => Some((&verb.name, &verb.params)),
            _ => None,
        })
        .filter(|(_, params)| params.first().is_some_and(|param| param.name == "self"))
        .map(|(name, _)| name.clone())
        .collect()
}

/// `Role::method` of every role that declares or performs a method `method`.
fn role_method_owners(program: &Program, method: &str) -> Vec<String> {
    let owners = program.declarations.iter().filter_map(|declaration| match declaration {
        TopLevelDecl::Role(role) if role.methods.iter().any(|item| item.name == method) => {
            Some(role_key(&role.name).to_owned())
        }
        TopLevelDecl::Perform(perform)
            if perform.methods.iter().any(|item| item.name == method) =>
        {
            Some(role_key(&perform.role_name).to_owned())
        }
        _ => None,
    });
    owners.collect::<BTreeSet<_>>().into_iter().map(|role| format!("{role}::{method}")).collect()
}
