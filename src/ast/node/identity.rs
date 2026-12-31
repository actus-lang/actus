//! Identities of the nodes of a declaration (ADR-0148, step M1).

/// The identity of one node inside the declaration that owns it.
///
/// REQ-CG-0048: a verb, a method of a `perform`, a constant and a pack each
/// own the nodes written in them: every expression, statement, block, place,
/// pattern, pattern binding, `case` branch and `for` binding. A node keeps its
/// identity for as long as it exists, and no two nodes of one owner share one.
/// A fact about a node (its type, the verb a call names) is recorded under the
/// owner and this identity, never under a source span, which a node made by
/// the compiler shares with the node it was made from.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct NodeId(u32);

impl NodeId {
    /// The position of the node in a table that holds one entry per node of
    /// its owner.
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Gives the nodes of one declaration their identities, in the order the
/// nodes are made.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NodeIds {
    next: u32,
}

impl NodeIds {
    /// REQ-CG-0048: the identity of a new node of the owner, different from
    /// every identity given before.
    pub fn fresh(&mut self) -> NodeId {
        let id = NodeId(self.next);
        // A node is at least one byte of source or one step of a rewriting of
        // it, so a declaration never holds 2^32 nodes.
        self.next = self.next.checked_add(1).expect("a declaration holds fewer than 2^32 nodes");
        id
    }

    /// The number of identities given, which is one more than the largest
    /// `NodeId::index` of the owner.
    pub const fn count(&self) -> usize {
        self.next as usize
    }

    /// The identities given, in the order they were given.
    pub fn given(&self) -> impl Iterator<Item = NodeId> {
        (0..self.next).map(NodeId)
    }
}
