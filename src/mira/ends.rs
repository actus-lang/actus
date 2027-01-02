//! Which values have an end that acts, and what is left to end of a value whose parts may have
//! left it.

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::ast::{DeclarationIdentity, HeldType, Holding, TypeId};

use super::body::{Body, is_value};
use super::declarations::Declarations;
use super::holdings::Held;
use super::place::{Part, Place, Projection, contents};

/// The types of the language whose values own storage or hold what was placed in them.
const LANGUAGE_OWNERS: [&str; 4] = ["Arena", "Boxed", "Buffer", "Region"];

/// Which values of a program have an end that acts.
pub(crate) struct TypeEnds<'a> {
    types: &'a Declarations<'a>,
    /// The type parameters that only a number can be given for, where the types are those of a
    /// generic verb.
    numeric_parameters: &'a [String],
    /// The types that were judged so far, and whether the end of an owner of each one acts. Types
    /// that hold one another many times are judged once.
    judged: RefCell<BTreeMap<TypeId, bool>>,
}

/// What the end of a value does, for the values of one body.
pub(super) struct Ends<'a> {
    of_types: TypeEnds<'a>,
    pub(super) body: &'a Body,
}

/// One end that is left to perform.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Ending {
    /// The value at the place ends whole.
    Value(Place),
    /// The box at the place has lost a part of its contents, and its block is freed.
    /// REQ-CG-0115
    Block(Place),
}

impl Ending {
    pub(super) fn into_place(self) -> Place {
        match self {
            Self::Value(place) | Self::Block(place) => place,
        }
    }
}

impl<'a> TypeEnds<'a> {
    /// For the values of a program in which every type parameter has its type.
    pub(crate) fn of(types: &'a Declarations<'a>) -> Self {
        Self::among(types, &[])
    }

    fn among(types: &'a Declarations<'a>, numeric_parameters: &'a [String]) -> Self {
        Self { types, numeric_parameters, judged: RefCell::new(BTreeMap::new()) }
    }
}

impl<'a> Ends<'a> {
    pub(super) fn of(types: &'a Declarations<'a>, body: &'a Body) -> Self {
        Self { of_types: TypeEnds::among(types, &body.numeric_parameters), body }
    }
}

impl TypeEnds<'_> {
    /// Whether the end of what a slot holds acts: it releases storage, performs a drop contract or
    /// leaves only zeroes behind, for the value or for a part that it owns. A view and a loan
    /// belong to another owner. A value of a type parameter is judged for the worst case, a type
    /// whose end acts.
    /// REQ-CG-0112, REQ-CLEAN-0020, REQ-CLEAN-0079, REQ-CLEAN-0103, REQ-VIEW-0098
    pub(crate) fn act(&self, held: HeldType) -> bool {
        if held.holding != Holding::Owned || self.is_value(held.ty) {
            return false;
        }
        if let Some(acts) = self.judged.borrow().get(&held.ty) {
            return *acts;
        }
        let acts = self.owner_acts(held);
        self.judged.borrow_mut().insert(held.ty, acts);
        acts
    }

    /// [`Ends::act`] for an owner whose type is not judged yet.
    fn owner_acts(&self, held: HeldType) -> bool {
        match held.ty.declaration().identity() {
            DeclarationIdentity::GenericParameter { .. } => return true,
            DeclarationIdentity::Builtin { name } if LANGUAGE_OWNERS.contains(&name.as_str()) => {
                return true;
            }
            _ => {}
        }
        if self.by_contract(held.ty) || self.types.is_zero_on_drop(held.ty) {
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
    fn by_contract(&self, ty: TypeId) -> bool {
        self.types.contracts().any(|contract| self.may_be(ty, contract))
    }

    /// Whether `ty` is the type `instance`, or may be it where its type parameters are given their
    /// types.
    fn may_be(&self, ty: TypeId, instance: TypeId) -> bool {
        let may_hold =
            |(held, given): (&HeldType, &HeldType)| match held.ty.declaration().identity() {
                DeclarationIdentity::GenericParameter { .. } => {
                    !self.is_value(held.ty) || self.is_value(given.ty)
                }
                _ => held.holding == given.holding && self.may_be(held.ty, given.ty),
            };
        ty.declaration() == instance.declaration()
            && ty.arguments().len() == instance.arguments().len()
            && ty.arguments().iter().zip(instance.arguments()).all(may_hold)
    }

    fn is_value(&self, ty: TypeId) -> bool {
        is_value(ty, self.numeric_parameters)
    }
}

impl Ends<'_> {
    /// [`TypeEnds::act`] for the values of the body.
    pub(super) fn act(&self, held: HeldType) -> bool {
        self.of_types.act(held)
    }

    /// [`TypeEnds::by_contract`] for the types of the body.
    pub(super) fn by_contract(&self, ty: TypeId) -> bool {
        self.of_types.by_contract(ty)
    }

    /// The places that an end of the value at `place` has to end, when `held` says what has left
    /// its local: the place itself while the value is whole, and otherwise the parts that are still
    /// there, the one that is declared last first. Of an enum that holds a known variant only the
    /// slots of that variant are there. An array ends as one value. A box that lost a part of its
    /// contents frees its block behind what is left in it.
    /// REQ-CG-0112, REQ-CG-0115, REQ-CLEAN-0013, REQ-CLEAN-0019, REQ-STD-0023
    pub(super) fn left_at(&self, place: &Place, held: &Held) -> Vec<Ending> {
        let acts = |ty: TypeId| self.act(HeldType { ty, holding: Holding::Owned });
        let slot = place.slot(self.body).filter(|slot| acts(slot.ty));
        let Some(slot) = slot.filter(|_| !held.lacks(place)) else { return Vec::new() };
        let ty = slot.ty;
        let is_whole = held.is_whole(place);
        if let (false, Some(contents)) = (is_whole, contents(slot)) {
            let mut left = self.left_at(&place.clone().then(Part::Contents, contents), held);
            left.push(Ending::Block(place.clone()));
            return left;
        }
        let known = held.variant_at(place);
        let slots = self.of_types.types.slots(ty);
        if slots.is_empty() || is_whole && (known.is_none() || self.by_contract(ty)) {
            return vec![Ending::Value(place.clone())];
        }
        let is_there = |slot: &Projection| match (&slot.part, known) {
            (Part::Payload { variant, .. }, Some(known)) => *variant == known,
            _ => true,
        };
        let slots = slots.into_iter().rev();
        let slots = slots.filter(|slot| is_there(slot) && self.act(slot.held));
        let parts = slots.map(|slot| place.clone().then(slot.part, slot.held));
        match is_whole {
            true => parts.take(1).map(|_| Ending::Value(place.clone())).collect(),
            false => parts.flat_map(|part| self.left_at(&part, held)).collect(),
        }
    }
}
