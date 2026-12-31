//! Where a value lies: a participant, or a part of the value of one.

use crate::ast::{HeldType, Holding, Role};

use super::body::{Body, LocalId};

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
    /// The type of the part, held as the slot that it lies in holds it: a field that is declared
    /// `abs` observes.
    pub held: HeldType,
}

/// The part of a value that a projection leads to.
#[derive(Clone, Debug, Eq, PartialEq)]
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

    /// The part of the place that `part` leads to, whose type is `held`.
    pub fn then(mut self, part: Part, held: HeldType) -> Self {
        self.path.push(Projection { part, held });
        self
    }

    /// The type of the value at the place, held as the place holds it; `None` when the body has no
    /// such local.
    pub fn held(&self, body: &Body) -> Option<HeldType> {
        self.path.last().map(|projection| projection.held).or_else(|| {
            let local = body.local(self.local)?;
            let holding = match local.role {
                Some(Role::Abs) => Holding::Observed,
                Some(Role::Ins) => Holding::Lent,
                Some(Role::Erg | Role::Dat) | None => Holding::Owned,
            };
            Some(HeldType { ty: local.ty, holding })
        })
    }
}
