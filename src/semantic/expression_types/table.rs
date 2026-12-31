//! The records of what the nodes of a program hand over (ADR-0148, step M1).

use crate::ast::{HeldType, NodeId, OwnerId};
use crate::semantic::node_records::{BodyRecords, ProgramRecords};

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

/// What the nodes of one owner hand over (REQ-CG-0050).
pub type BodyTypes = BodyRecords<NodeYield>;

/// What the nodes of one program hand over (REQ-CG-0050).
pub type ProgramTypes = ProgramRecords<NodeYield>;

impl BodyRecords<NodeYield> {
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

    /// What `node` hands over, when it has a record.
    pub(in crate::semantic) fn recorded(&self, node: NodeId) -> Option<NodeYield> {
        self.of_node(node).copied()
    }
}

impl ProgramRecords<NodeYield> {
    /// REQ-CG-0050: what every node hands over, owner by owner in the order of
    /// the program and node by node in the order the identities were given.
    pub fn records(&self) -> impl Iterator<Item = NodeYield> + '_ {
        self.iter().copied()
    }

    /// REQ-CG-0050: what the node `node` of `owner` hands over, read from its
    /// record.
    ///
    /// # Panics
    ///
    /// When the node has no record, as [`BodyTypes::yield_of`] does.
    pub fn yield_of(&self, owner: OwnerId, node: NodeId) -> NodeYield {
        let Some(body) = self.body(owner) else {
            panic!("REQ-CG-0050: {node:?} is asked what it hands over and {owner:?} has no record");
        };
        body.yield_of(node)
    }
}
