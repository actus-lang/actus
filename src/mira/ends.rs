//! Which values have an end that acts, and what is left to end of a value whose parts may have
//! left it.

use crate::ast::{DeclarationIdentity, HeldType, Holding, TypeId};

use super::body::Body;
use super::declarations::Declarations;
use super::holdings::Held;
use super::place::{Part, Place, Projection};

/// The types of the language whose values own storage or hold what was placed in them.
const LANGUAGE_OWNERS: [&str; 4] = ["Arena", "Boxed", "Buffer", "Region"];

/// What the end of a value does, for the values of one body.
pub(super) struct Ends<'a> {
    pub(super) types: &'a Declarations<'a>,
    pub(super) body: &'a Body,
}

impl Ends<'_> {
    /// Whether the end of what a slot holds acts: it releases storage or performs a drop contract,
    /// for the value or for a part that it owns. A view and a loan belong to another owner. A
    /// value of a type parameter is judged for the worst case, a type whose end acts.
    /// REQ-CG-0112, REQ-CLEAN-0103, REQ-VIEW-0098
    pub(super) fn act(&self, held: HeldType) -> bool {
        if held.holding != Holding::Owned || self.body.is_scalar(held.ty) {
            return false;
        }
        match held.ty.declaration().identity() {
            DeclarationIdentity::GenericParameter { .. } => return true,
            DeclarationIdentity::Builtin { name } if LANGUAGE_OWNERS.contains(&name.as_str()) => {
                return true;
            }
            _ => {}
        }
        if self.by_contract(held.ty) {
            return true;
        }
        match held.ty.declaration().identity() {
            DeclarationIdentity::Builtin { name } if !self.types.is_enum(held.ty) => {
                name == "Array" && held.ty.arguments().iter().any(|element| self.act(*element))
            }
            _ => self.types.slots(held.ty).iter().any(|slot| self.act(slot.held)),
        }
    }

    /// Whether a drop contract ends a value of the type `ty`. It takes the whole value, so no part
    /// of it ends by itself.
    /// REQ-CLEAN-0102, REQ-CLEAN-0107
    pub(super) fn by_contract(&self, ty: TypeId) -> bool {
        self.types.contracts().any(|contract| self.may_be(ty, contract))
    }

    /// Whether `ty` is the type `instance`, or may be it where its type parameters are given their
    /// types.
    fn may_be(&self, ty: TypeId, instance: TypeId) -> bool {
        let may_hold =
            |(held, given): (&HeldType, &HeldType)| match held.ty.declaration().identity() {
                DeclarationIdentity::GenericParameter { .. } => {
                    !self.body.is_scalar(held.ty) || self.body.is_scalar(given.ty)
                }
                _ => held.holding == given.holding && self.may_be(held.ty, given.ty),
            };
        ty.declaration() == instance.declaration()
            && ty.arguments().len() == instance.arguments().len()
            && ty.arguments().iter().zip(instance.arguments()).all(may_hold)
    }

    /// The places that an end of the value at `place` has to end, when `held` says what has left
    /// its local: the place itself while the value is whole, and otherwise the parts that are still
    /// there, the one that is declared last first. Of an enum that holds a known variant only the
    /// slots of that variant are there. An array and a box end as one value.
    /// REQ-CG-0112, REQ-CLEAN-0013, REQ-CLEAN-0019
    pub(super) fn left_at(&self, place: &Place, held: &Held) -> Vec<Place> {
        let acts = |ty: TypeId| self.act(HeldType { ty, holding: Holding::Owned });
        let Some(ty) = place.slot(self.body).map(|slot| slot.ty).filter(|ty| acts(*ty)) else {
            return Vec::new();
        };
        if held.lacks(place) {
            return Vec::new();
        }
        let is_whole = held.is_whole(place);
        let known = held.variant_at(place);
        let slots = self.types.slots(ty);
        if slots.is_empty() || is_whole && (known.is_none() || self.by_contract(ty)) {
            return vec![place.clone()];
        }
        let is_there = |slot: &Projection| match (&slot.part, known) {
            (Part::Payload { variant, .. }, Some(known)) => *variant == known,
            _ => true,
        };
        let slots = slots.into_iter().rev();
        let slots = slots.filter(|slot| is_there(slot) && self.act(slot.held));
        let parts = slots.map(|slot| place.clone().then(slot.part, slot.held));
        match is_whole {
            true => parts.take(1).map(|_| place.clone()).collect(),
            false => parts.flat_map(|part| self.left_at(&part, held)).collect(),
        }
    }
}
