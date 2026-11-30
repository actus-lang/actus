use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use crate::ast::{Program, TopLevelDecl};
use crate::lexer::SourceSpan;

use super::super::super::errors::{SemanticError, SemanticErrorKind};
use super::call_edges::role_key;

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
    notes: RefCell<Vec<CollisionNote>>,
}

impl CallNames {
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
        Self { self_verbs, collisions, notes: RefCell::new(Vec::new()) }
    }

    pub(super) fn collides(&self, callee: &str) -> bool {
        self.collisions.contains_key(callee)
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
