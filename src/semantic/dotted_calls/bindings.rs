//! The bindings in scope at a dotted call: the role each declaration wrote.

use crate::ast::Role;

/// A name that a parameter, a local, a loop or a pattern declares.
pub(super) struct BindingFact {
    pub(super) name: String,
    /// The role written at the declaration.
    pub(super) role: Role,
    /// Whether the role was written at the declaration of a parameter or a
    /// local; a loop or pattern binding takes its role from the construct, so
    /// no applicability rests on it.
    pub(super) declared: bool,
}

/// The bindings in scope, innermost last.
#[derive(Default)]
pub(super) struct Scope {
    bindings: Vec<BindingFact>,
}

impl Scope {
    pub(super) fn bind(&mut self, fact: BindingFact) {
        self.bindings.push(fact);
    }

    pub(super) fn lookup(&self, name: &str) -> Option<&BindingFact> {
        self.bindings.iter().rev().find(|binding| binding.name == name)
    }

    /// The number of bindings now in scope, to leave a block with.
    pub(super) fn mark(&self) -> usize {
        self.bindings.len()
    }

    pub(super) fn leave(&mut self, mark: usize) {
        self.bindings.truncate(mark);
    }
}
