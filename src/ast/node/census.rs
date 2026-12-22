//! The count of the nodes of a program by identity (ADR-0148, step M1).

use std::collections::BTreeMap;

use crate::ast::{Block, Node, NodeId, NodeIds, Program};

/// A node whose identity breaks REQ-CG-0048.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NodeIdentityFault {
    /// The verb, the method (`Role for Type::name`), the constant or the pack
    /// that owns the node, by the name its [`crate::ast::Owner`] has.
    pub owner: String,
    pub id: NodeId,
    pub kind: NodeIdentityFaultKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeIdentityFaultKind {
    /// The owner never gave this identity.
    NotGiven,
    /// This many nodes of the owner have the identity.
    Shared(usize),
}

impl Program {
    /// REQ-CG-0048: the nodes whose identity the owner did not give, and the
    /// identities that more than one node of an owner has, for every owner
    /// [`Program::owners`] yields. A program that keeps the rule has none.
    pub fn node_identity_faults(&self) -> Vec<NodeIdentityFault> {
        let mut faults = Vec::new();
        for owner in self.owners() {
            let mut census = Census::default();
            owner.for_each_node(|node| census.node(node));
            census.report(&owner.name, owner.node_ids, &mut faults);
        }
        faults
    }

    /// REQ-CG-0048: in a build with debug assertions, stops the compiler when
    /// a node of the program, as it is `phase`, has an identity that its owner
    /// did not give or that another node of the owner has.
    pub(crate) fn assert_node_identities(&self, phase: &str) {
        debug_assert!(
            self.node_identity_faults().is_empty(),
            "REQ-CG-0048 does not hold {phase}: {:?}",
            self.node_identity_faults()
        );
    }
}

impl Block {
    /// REQ-CG-0048: [`Program::node_identity_faults`] for the nodes of one
    /// block of `owner`, counted against the identities `given`.
    pub(crate) fn node_identity_faults(
        &self,
        owner: &str,
        given: &NodeIds,
    ) -> Vec<NodeIdentityFault> {
        let mut faults = Vec::new();
        let mut census = Census::default();
        self.for_each_node(|node| census.node(node));
        census.report(owner, given, &mut faults);
        faults
    }
}

/// How many nodes of one owner have each identity.
#[derive(Default)]
struct Census {
    nodes: BTreeMap<NodeId, usize>,
}

impl Census {
    fn node(&mut self, node: Node<'_>) {
        *self.nodes.entry(node.id()).or_default() += 1;
    }

    fn report(self, owner: &str, given: &NodeIds, faults: &mut Vec<NodeIdentityFault>) {
        for (id, nodes) in self.nodes {
            let kind = if id.index() >= given.count() {
                NodeIdentityFaultKind::NotGiven
            } else if nodes > 1 {
                NodeIdentityFaultKind::Shared(nodes)
            } else {
                continue;
            };
            faults.push(NodeIdentityFault { owner: owner.to_owned(), id, kind });
        }
    }
}
