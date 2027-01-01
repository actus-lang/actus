//! Where a value lies: a participant, or a part of the value of one.

use crate::ast::{BOXED_TYPE_NAME, HeldType, Holding};

use super::body::{Body, Local, LocalId};

/// The value of a local, or a part of it that `path` leads to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Place {
    pub local: LocalId,
    pub path: Vec<Projection>,
}

/// One step into a value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Projection {
    pub part: Part,
    /// What the slot that the part lies in is declared to hold: a field that is declared `abs`
    /// observes.
    pub held: HeldType,
}

/// The part of a value that a projection leads to.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Part {
    /// The field `name` of a struct or a pack.
    Field { name: String },
    /// The payload slot `slot` of the variant `variant` of an enum, both by their place in the
    /// declaration. The enum holds that variant: a `switch` has said so.
    Payload { variant: usize, slot: usize },
    /// The element of an array or the byte of a `Buffer` whose number `index` holds. The program
    /// stops where there is none.
    Element { index: LocalId },
    /// What a box holds.
    Contents,
}

impl Place {
    /// The whole value of `local`.
    pub fn whole(local: LocalId) -> Self {
        Self { local, path: Vec::new() }
    }

    /// The participant that the place begins at, and those that hold the numbers of elements on the
    /// way to it.
    pub(crate) fn locals(&self) -> impl Iterator<Item = LocalId> {
        std::iter::once(self.local).chain(self.indices())
    }

    /// The locals that hold the numbers of elements on the way to the place.
    pub(super) fn indices(&self) -> impl Iterator<Item = LocalId> {
        self.path.iter().filter_map(|projection| match projection.part {
            Part::Element { index } => Some(index),
            Part::Field { .. } | Part::Payload { .. } | Part::Contents => None,
        })
    }

    /// The part of the place that `part` leads to, whose type is `held`.
    pub fn then(mut self, part: Part, held: HeldType) -> Self {
        self.path.push(Projection { part, held });
        self
    }

    /// What the slot at the end of the path holds, or the local when the place is a whole one;
    /// `None` when the body has no such local.
    pub fn slot(&self, body: &Body) -> Option<HeldType> {
        let last = self.path.last().map(|projection| projection.held);
        last.or_else(|| body.local(self.local).map(Local::held))
    }

    /// The value at the place and how the local reaches it. A part of what is observed is
    /// observed, whatever its slot owns, and a part of what is lent is lent.
    pub fn held(&self, body: &Body) -> Option<HeldType> {
        let slots = self.path.iter().map(|projection| projection.held.holding);
        let reached = std::iter::once(body.local(self.local)?.held().holding).chain(slots);
        let holding = reached.fold(Holding::Owned, |reached, slot| match (reached, slot) {
            (Holding::Observed, _) | (_, Holding::Observed) => Holding::Observed,
            (Holding::Lent, _) | (_, Holding::Lent) => Holding::Lent,
            (Holding::Owned, Holding::Owned) => Holding::Owned,
        });
        Some(HeldType { ty: self.slot(body)?.ty, holding })
    }
}

/// What a box holds; `None` for a value that is no box.
pub(super) fn contents(held: HeldType) -> Option<HeldType> {
    (held.language_name() == Some(BOXED_TYPE_NAME)).then(|| held.ty.arguments().first().copied())?
}
