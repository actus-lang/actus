//! What the instances of a generic verb keep of the verb as it is written (ADR-0154).
//!
//! The analysis judges a generic verb once, as it is written, with its type parameters. An
//! instance has the same body with the types of one call, and where it gives `Void` to a type
//! parameter a participant of that parameter holds nothing: what the verb writes for it can no
//! longer be read from the types of the instance. The analysis of the written verb therefore
//! keeps what it reads there, by the identity of the node (REQ-CG-0048), and the
//! specialization hands it to every instance of the verb.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{DeclarationId, GenericParam, NodeId, TypeName, VerbDecl};
use crate::semantic::analyzer::Analyzer;

/// What one generic verb writes, as the analysis of the written program reads it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WrittenVerb {
    /// The name of the generic verb.
    pub owner: String,
    /// The identity of the generic verb (ADR-0108), when it has one.
    pub verb: Option<DeclarationId>,
    /// REQ-CG-0057: the payload slots that the arguments of each constructor and the
    /// sub-patterns of each pattern stand for: the name of the slot of each one, in the order
    /// they are written.
    pub slots: BTreeMap<NodeId, Vec<String>>,
    /// REQ-CG-0054: the nodes that hand over a value of the type of a type parameter of the
    /// verb, each with the name of that parameter.
    pub parameter_values: BTreeMap<NodeId, String>,
}

impl WrittenVerb {
    /// An empty record for the generic verb `verb`.
    fn of(verb: &VerbDecl) -> Self {
        Self { owner: verb.name.clone(), verb: verb.identity, ..Self::default() }
    }

    /// Whether this is the record of the verb declared as `name` with `identity`.
    pub(crate) fn of_verb(&self, identity: Option<DeclarationId>, name: &str) -> bool {
        match (self.verb, identity) {
            (Some(verb), Some(identity)) => verb == identity,
            _ => self.owner == name,
        }
    }

    /// REQ-CG-0054, REQ-CG-0057: the nodes that hand over nothing in the instance of the verb
    /// that gives its type parameters `parameters` the types `arguments`: the nodes at which
    /// the verb hands over a value of a parameter that the instance gives `Void`.
    pub(crate) fn void_values(
        &self,
        parameters: &[GenericParam],
        arguments: &[TypeName],
    ) -> BTreeSet<NodeId> {
        let given = parameters.iter().zip(arguments);
        let void = given.filter(|(_, argument)| argument.holds_nothing());
        let void = void.map(|(parameter, _)| parameter.name.as_str()).collect::<BTreeSet<_>>();
        let of_void = self.parameter_values.iter().filter(|(_, name)| void.contains(name.as_str()));
        of_void.map(|(node, _)| *node).collect()
    }
}

impl Analyzer {
    /// Opens the record of what `verb` writes while the analysis judges it. A verb without
    /// type parameters has no instance, and nothing is kept for it.
    pub(in crate::semantic) fn open_written_verb(&mut self, verb: &VerbDecl) {
        self.written_verb = (!verb.generic_parameters.is_empty()).then(|| WrittenVerb::of(verb));
    }

    /// Closes the record of the generic verb that was judged and keeps it for the model.
    pub(in crate::semantic) fn close_written_verb(&mut self) {
        self.written_verbs.extend(self.written_verb.take());
    }

    /// REQ-CG-0057: keeps, for the instances of the generic verb that is judged, the slots
    /// that the arguments of the constructor, or the sub-patterns of the pattern, `node` stand
    /// for: `names` holds the name of the slot of each one, in the order they are written.
    pub(in crate::semantic) fn record_written_slots(&mut self, node: NodeId, names: Vec<String>) {
        if let Some(written) = self.written_verb.as_mut().filter(|_| !names.is_empty()) {
            written.slots.insert(node, names);
        }
    }
}
