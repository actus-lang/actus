//! The records that the analysis keeps of the nodes of a program (ADR-0148, step M1): one dense
//! table for each owner, with one place for each identity that the owner gave. What a record says
//! is up to its reader: what a node hands over, or what a call or a variant names.
//!
//! REQ-CG-0050: a record names a node by its owner and its identity (REQ-CG-0048) and is written
//! once.

use std::collections::BTreeMap;

use crate::ast::{NodeId, Owner, OwnerId};

/// A record that was refused because its node already had a different one
/// (REQ-CG-0050).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::semantic) struct Contradiction<R> {
    pub(in crate::semantic) node: NodeId,
    /// The record the node has and keeps.
    pub(in crate::semantic) recorded: R,
    /// The record that was refused.
    pub(in crate::semantic) offered: R,
}

/// The records of the nodes of one owner, by the identity of the node.
///
/// While the analysis judges the owner the table also holds the records of
/// the operands the analysis makes in order to act on them once, whose
/// identities lie past those of the nodes of the body (REQ-CG-0048);
/// [`ProgramRecords::keep`] cuts them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BodyRecords<R> {
    nodes: Vec<Option<R>>,
    contradictions: Vec<Contradiction<R>>,
}

impl<R> Default for BodyRecords<R> {
    fn default() -> Self {
        Self { nodes: Vec::new(), contradictions: Vec::new() }
    }
}

impl<R: Eq> BodyRecords<R> {
    /// REQ-CG-0050: records `record` for `node`. A node is recorded once
    /// and its record never changes: an equal second record is accepted, and
    /// a different one is refused and kept as a contradiction, which the
    /// check of the records reports.
    pub fn record(&mut self, node: NodeId, record: R)
    where
        R: Clone,
    {
        let place = node.index();
        if place >= self.nodes.len() {
            self.nodes.resize_with(place + 1, || None);
        }
        match &self.nodes[place] {
            None => self.nodes[place] = Some(record),
            Some(recorded) if *recorded == record => {}
            Some(recorded) => {
                let recorded = recorded.clone();
                self.contradictions.push(Contradiction { node, recorded, offered: record });
            }
        }
    }

    /// The record of `node`, when it has one.
    pub(in crate::semantic) fn of_node(&self, node: NodeId) -> Option<&R> {
        self.nodes.get(node.index())?.as_ref()
    }

    /// The number of places of the table. [`ProgramRecords::keep`] gives a
    /// table one place per identity its owner gave.
    pub(in crate::semantic) fn places(&self) -> usize {
        self.nodes.len()
    }

    /// The records that were refused, in the order they were offered.
    pub(in crate::semantic) fn contradictions(&self) -> &[Contradiction<R>] {
        &self.contradictions
    }
}

/// The records of every owner of one program (REQ-CG-0050), by the place of
/// the owner in that program. The fields are private: a place names an owner
/// in one program only (REQ-CG-0053), so the records are reached through the
/// analysis that returns them together with their program.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProgramRecords<R> {
    bodies: BTreeMap<OwnerId, BodyRecords<R>>,
}

impl<R> Default for ProgramRecords<R> {
    fn default() -> Self {
        Self { bodies: BTreeMap::new() }
    }
}

impl<R: Clone + Eq> ProgramRecords<R> {
    /// REQ-CG-0050: keeps `body`, the records made while the analysis judged
    /// `owner`. The table gets exactly one place per identity the owner gave:
    /// the record of an operand that is no node of the body is cut
    /// (REQ-CG-0048). An owner that is kept again is recorded again, node by
    /// node, under the rule of [`BodyRecords::record`].
    pub fn keep(&mut self, owner: &Owner<'_>, mut body: BodyRecords<R>) {
        body.nodes.resize_with(owner.node_ids.count(), || None);
        let Some(kept) = self.bodies.get_mut(&owner.id) else {
            self.bodies.insert(owner.id, body);
            return;
        };
        for (node, record) in owner.node_ids.given().zip(body.nodes) {
            record.into_iter().for_each(|record| kept.record(node, record));
        }
        kept.contradictions.extend(body.contradictions);
    }
}

impl<R> ProgramRecords<R> {
    /// REQ-CG-0050: every record that is kept, owner by owner in the order of
    /// the program and node by node in the order the identities were given.
    pub fn iter(&self) -> impl Iterator<Item = &R> + '_ {
        self.bodies.values().flat_map(|body| body.nodes.iter().flatten())
    }

    /// The records of `owner`, when the analysis kept any.
    pub(in crate::semantic) fn body(&self, owner: OwnerId) -> Option<&BodyRecords<R>> {
        self.bodies.get(&owner)
    }

    /// The places that records were kept under, in the order of the places.
    pub(in crate::semantic) fn kept_places(&self) -> impl Iterator<Item = OwnerId> {
        self.bodies.keys().copied()
    }
}
