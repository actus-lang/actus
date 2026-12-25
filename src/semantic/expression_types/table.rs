//! The records of what the nodes of a program hand over (ADR-0148, step M1).
//!
//! REQ-CG-0050: a record names a node by its owner and its identity
//! (REQ-CG-0048). The records of one owner stand in one dense table, one place
//! per identity the owner gave, and a record is written once.

use std::collections::BTreeMap;

use crate::ast::{HeldType, NodeId, Owner, OwnerId};

/// What a node hands to the place it stands in (REQ-CG-0050).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeYield {
    /// A value of a type, held the way the record says: owned, observed or
    /// lent (REQ-CG-0052).
    Value(HeldType),
    /// Nothing (REQ-CG-0051): the action has no result, or the node is an
    /// `if` or a `case` whose value no place receives.
    Nothing,
    /// No control (REQ-CG-0051): it leaves on every path through the node, so no value arrives and
    /// lowering reads nothing here. `named` is the type that the form of the node names, held as
    /// it says: the place that would receive the value is judged with it, as the code after a
    /// `return` is (REQ-TYPE-0063). `None` when the form names none.
    Leaves { named: Option<HeldType> },
}

impl NodeYield {
    /// The type of the value, or the one that the form names where control leaves.
    pub(in crate::semantic) fn named_type(self) -> Option<HeldType> {
        match self {
            Self::Value(held) => Some(held),
            Self::Nothing => None,
            Self::Leaves { named } => named,
        }
    }
}

/// A record that was refused because its node already had a different one
/// (REQ-CG-0050).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Contradiction {
    pub(super) node: NodeId,
    /// The record the node has and keeps.
    pub(super) recorded: NodeYield,
    /// The record that was refused.
    pub(super) offered: NodeYield,
}

/// The records of the nodes of one owner, by the identity of the node.
///
/// While the analysis judges the owner the table also holds the records of
/// the operands the analysis makes in order to act on them once, whose
/// identities lie past those of the nodes of the body (REQ-CG-0048);
/// [`ProgramTypes::keep`] cuts them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BodyTypes {
    nodes: Vec<Option<NodeYield>>,
    contradictions: Vec<Contradiction>,
}

impl BodyTypes {
    /// REQ-CG-0050: records what `node` hands over. A node is recorded once
    /// and its record never changes: an equal second record is accepted, and
    /// a different one is refused and kept as a contradiction, which
    /// [`crate::semantic::Analysis::type_faults`] reports.
    pub fn record(&mut self, node: NodeId, handed: NodeYield) {
        let place = node.index();
        if place >= self.nodes.len() {
            self.nodes.resize(place + 1, None);
        }
        match self.nodes[place] {
            None => self.nodes[place] = Some(handed),
            Some(recorded) if recorded == handed => {}
            Some(recorded) => {
                self.contradictions.push(Contradiction { node, recorded, offered: handed });
            }
        }
    }

    /// REQ-CG-0050: what `node` hands over, read from its record.
    ///
    /// # Panics
    ///
    /// When the node has no record: the question is asked before the analysis
    /// finished the node, which is a fault of the compiler and never of the
    /// program.
    pub fn yield_of(&self, node: NodeId) -> NodeYield {
        let Some(handed) = self.recorded(node) else {
            panic!("REQ-CG-0050: {node:?} is asked what it hands over and has no record");
        };
        handed
    }

    /// The record of `node`, when it has one.
    pub(super) fn recorded(&self, node: NodeId) -> Option<NodeYield> {
        self.nodes.get(node.index()).copied().flatten()
    }

    /// The number of places of the table. [`ProgramTypes::keep`] gives a
    /// table one place per identity its owner gave.
    pub(super) fn places(&self) -> usize {
        self.nodes.len()
    }

    /// The records that were refused, in the order they were offered.
    pub(super) fn contradictions(&self) -> &[Contradiction] {
        &self.contradictions
    }
}

/// The records of every owner of one program (REQ-CG-0050), by the place of
/// the owner in that program. The fields are private: a place names an owner
/// in one program only (REQ-CG-0053), so the records are reached through the
/// analysis that returns them together with their program.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProgramTypes {
    bodies: BTreeMap<OwnerId, BodyTypes>,
}

impl ProgramTypes {
    /// REQ-CG-0050: keeps `body`, the records made while the analysis judged
    /// `owner`. The table gets exactly one place per identity the owner gave:
    /// the record of an operand that is no node of the body is cut
    /// (REQ-CG-0048). An owner that is kept again is recorded again, node by
    /// node, under the rule of [`BodyTypes::record`].
    pub fn keep(&mut self, owner: &Owner<'_>, mut body: BodyTypes) {
        body.nodes.resize(owner.node_ids.count(), None);
        let Some(kept) = self.bodies.get_mut(&owner.id) else {
            self.bodies.insert(owner.id, body);
            return;
        };
        for (node, handed) in owner.node_ids.given().zip(body.nodes) {
            handed.into_iter().for_each(|handed| kept.record(node, handed));
        }
        kept.contradictions.extend(body.contradictions);
    }

    /// REQ-CG-0050: every record that is kept, owner by owner in the order of
    /// the program and node by node in the order the identities were given.
    pub fn records(&self) -> impl Iterator<Item = NodeYield> + '_ {
        self.bodies.values().flat_map(|body| body.nodes.iter().copied().flatten())
    }

    /// REQ-CG-0050: what the node `node` of `owner` hands over, read from its
    /// record.
    ///
    /// # Panics
    ///
    /// When the node has no record, as [`BodyTypes::yield_of`] does.
    pub fn yield_of(&self, owner: OwnerId, node: NodeId) -> NodeYield {
        let Some(body) = self.bodies.get(&owner) else {
            panic!("REQ-CG-0050: {node:?} is asked what it hands over and {owner:?} has no record");
        };
        body.yield_of(node)
    }

    /// The records of `owner`, when the analysis kept any.
    pub(super) fn body(&self, owner: OwnerId) -> Option<&BodyTypes> {
        self.bodies.get(&owner)
    }

    /// The places that records were kept under, in the order of the places.
    pub(super) fn kept_places(&self) -> impl Iterator<Item = OwnerId> {
        self.bodies.keys().copied()
    }
}
