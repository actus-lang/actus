//! What the locals of a body hold before each of its actions, on every path that leads there.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{Holding, Role};

use super::action::{Operand, StatementKind, TerminatorKind};
use super::body::{BlockId, Body, Local, LocalId, LocalKind};
use super::ends::{Ending, Ends};
use super::place::{Part, Place};
use super::validation::BodyFaultKind;

type Path = Vec<Part>;

/// What a local that has storage holds.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Held {
    /// The parts that hold nothing on one of the paths. The empty path is the whole value, and no
    /// part of a part that is named here is named as well.
    left: BTreeSet<Path>,
    /// The variant that an enum holds on every path, where a `switch` has said so.
    known: BTreeMap<Path, usize>,
}

impl Held {
    fn nothing() -> Self {
        Self { left: BTreeSet::from([Path::new()]), known: BTreeMap::new() }
    }

    fn path(place: &Place) -> Path {
        place.path.iter().map(|projection| projection.part.clone()).collect()
    }

    /// Whether the value at `place`, or one that it is a part of, has left.
    /// REQ-CLEAN-0062
    pub(super) fn lacks(&self, place: &Place) -> bool {
        let path = Self::path(place);
        self.left.iter().any(|left| path.starts_with(left))
    }

    /// Whether no part of the value at `place` has left it.
    pub(super) fn is_whole(&self, place: &Place) -> bool {
        let path = Self::path(place);
        !self.left.iter().any(|left| left.starts_with(&path) || path.starts_with(left))
    }

    /// The variant that the enum at `place` holds, when it is known.
    pub(super) fn variant_at(&self, place: &Place) -> Option<usize> {
        self.known.get(&Self::path(place)).copied()
    }

    /// Whether the value that `place` leads to is there: each payload slot on the way is one of the
    /// variant that its enum holds.
    fn is_reached(&self, place: &Place) -> bool {
        let path = Self::path(place);
        path.iter().enumerate().all(|(step, part)| match part {
            Part::Payload { variant, .. } => self.known.get(&path[..step]) == Some(variant),
            _ => true,
        })
    }

    /// The place holds a new value, of which nothing is known.
    fn fill(&mut self, place: &Place) {
        let path = Self::path(place);
        self.left.retain(|left| !left.starts_with(&path));
        self.known.retain(|known, _| !known.starts_with(&path));
    }

    /// The value at the place leaves it.
    fn leave(&mut self, place: &Place) {
        if !self.lacks(place) {
            self.fill(place);
            self.left.insert(Self::path(place));
        }
    }

    /// What is known where this state and `other` meet.
    fn meeting(&self, other: &Self) -> Self {
        let all = self.left.union(&other.left);
        let inside = |path: &&Path| {
            let mut wider = self.left.iter().chain(&other.left);
            !wider.any(|left| left.len() < path.len() && path.starts_with(left))
        };
        let left = all.filter(inside).cloned().collect();
        let known = self.known.iter().filter(|(path, known)| other.known.get(*path) == Some(known));
        let known = known.map(|(path, variant)| (path.clone(), *variant)).collect();
        Self { left, known }
    }

    /// What `other` holds, with the variants that are known here.
    fn known_as(&self, other: &Self) -> Self {
        Self { left: other.left.clone(), known: self.known.clone() }
    }
}

/// The locals that have storage, and what each of them holds.
pub(super) type Locals = BTreeMap<LocalId, Held>;

/// One walk through the actions of a block: what each action needs, and what it leaves behind.
pub(super) struct Walk<'a> {
    pub(super) body: &'a Body,
    pub(super) ends: &'a Ends<'a>,
    pub(super) locals: Locals,
    /// The rules that the last actions broke.
    pub(super) faults: Vec<BodyFaultKind>,
}

/// What the locals hold where each block begins; `None` for a block that is not reached.
pub(super) fn at_entries(ends: &Ends<'_>) -> Vec<Option<Locals>> {
    let body = ends.body;
    let mut entries = vec![None; body.blocks.len()];
    let of_the_caller = body.locals.iter().enumerate().filter_map(|(place, local)| {
        let held = match local.kind {
            LocalKind::Parameter { .. } => Held::default(),
            LocalKind::Result => Held::nothing(),
            LocalKind::Binding { .. } | LocalKind::Temporary => return None,
        };
        Some((LocalId(place), held))
    });
    entries[Body::ENTRY.0] = Some(of_the_caller.collect::<Locals>());
    let mut waiting = BTreeSet::from([Body::ENTRY]);
    while let Some(block) = waiting.pop_first() {
        let (Some(content), Some(entry)) = (body.block(block), entries[block.0].clone()) else {
            continue;
        };
        let mut walk = Walk { body, ends, locals: entry, faults: Vec::new() };
        content.statements.iter().for_each(|statement| walk.statement(&statement.kind));
        walk.terminator(&content.terminator.kind);
        for (next, arriving) in walk.ways(&content.terminator.kind) {
            let met = match &entries[next.0] {
                Some(known) => meeting(known, &arriving),
                None => arriving,
            };
            if entries[next.0].as_ref() != Some(&met) {
                entries[next.0] = Some(met);
                waiting.insert(next);
            }
        }
    }
    entries
}

fn meeting(known: &Locals, arriving: &Locals) -> Locals {
    let both = known.iter().filter_map(|(local, held)| Some((local, held, arriving.get(local)?)));
    both.map(|(local, held, arriving)| (*local, held.meeting(arriving))).collect()
}

impl Walk<'_> {
    pub(super) fn statement(&mut self, statement: &StatementKind) {
        match statement {
            StatementKind::Assign { target, value } => {
                self.operands(value.operands());
                self.fill(target);
            }
            StatementKind::StorageLive(local) if !self.is_of_the_caller(*local) => {
                if self.locals.insert(*local, Held::nothing()).is_some() {
                    self.faults.push(BodyFaultKind::StorageTwice(*local));
                }
            }
            StatementKind::StorageDead(local) if !self.is_of_the_caller(*local) => {
                self.require_storage(*local);
                self.require_nothing_left(*local);
                self.locals.remove(local);
            }
            StatementKind::StorageLive(local) | StatementKind::StorageDead(local) => {
                self.faults.push(BodyFaultKind::StorageOfCaller(*local));
            }
            StatementKind::End(place) => {
                self.require_value(place);
                self.leave(place);
            }
            StatementKind::Free(place) => {
                self.require_emptied(place);
                self.leave(place);
            }
        }
    }

    pub(super) fn terminator(&mut self, terminator: &TerminatorKind) {
        match terminator {
            TerminatorKind::SwitchBool { condition, .. } => self.operands(vec![condition]),
            TerminatorKind::SwitchTag { subject, .. } => self.require_value(subject),
            TerminatorKind::Call { arguments, result, .. } => {
                self.operands(arguments.iter().map(|argument| &argument.operand).collect());
                result.iter().for_each(|result| self.fill(result));
            }
            TerminatorKind::Box { value, result, .. } => {
                self.operands(value.operands());
                self.fill(result);
            }
            TerminatorKind::Return => self.returned(),
            TerminatorKind::Goto(_) => {}
        }
    }

    /// Where control goes from `terminator`, and what the locals hold there. The block of a variant
    /// knows which one its subject holds. Where a value got no block, its parts are still there.
    /// REQ-STD-0022
    pub(super) fn ways(&self, terminator: &TerminatorKind) -> Vec<(BlockId, Locals)> {
        let plain = |next: BlockId| (next, self.locals.clone());
        match terminator {
            TerminatorKind::SwitchTag { subject, arms, otherwise } => {
                let arms = arms.iter().map(|arm| {
                    let (next, mut locals) = plain(arm.block);
                    if let Some(held) = locals.get_mut(&subject.local) {
                        held.known.insert(Held::path(subject), arm.variant);
                    }
                    (next, locals)
                });
                arms.chain(otherwise.iter().copied().map(plain)).collect()
            }
            TerminatorKind::Box { value, built, refused, .. } => {
                let (_, mut kept) = plain(*refused);
                for operand in value.operands() {
                    if let Operand::HandedOver(place) = operand
                        && let Some(held) = kept.get_mut(&place.local)
                    {
                        held.fill(place);
                    }
                }
                vec![plain(*built), (*refused, kept)]
            }
            _ => terminator.successors().into_iter().map(plain).collect(),
        }
    }

    /// Where the body returns, the result holds a value, what was lent is whole again, every owner
    /// has ended or left, and only what the caller holds has storage.
    /// REQ-CG-0103, REQ-CG-0112
    fn returned(&mut self) {
        for local in self.locals.keys().copied().collect::<Vec<_>>() {
            match self.body.local(local) {
                Some(Local { kind: LocalKind::Result, .. }) => {
                    self.require_value(&Place::whole(local));
                }
                Some(Local { kind: LocalKind::Parameter { .. }, .. }) => {
                    self.require_nothing_left(local);
                }
                _ => self.faults.push(BodyFaultKind::StorageLeft(local)),
            }
        }
    }

    fn is_of_the_caller(&self, local: LocalId) -> bool {
        self.body.local(local).is_some_and(|local| local.kind.is_of_the_caller())
    }

    /// The action takes every operand before it acts, and what it is handed is gone afterwards.
    fn operands(&mut self, operands: Vec<&Operand>) {
        for operand in operands {
            let Some(place) = operand.place() else { continue };
            self.require_value(place);
            if matches!(operand, Operand::HandedOver(_)) {
                self.hand_over(place);
            }
        }
    }

    /// `place` holds a value from now on. Nothing may be there that has to end, and a part is
    /// filled only in a value that is there.
    fn fill(&mut self, place: &Place) {
        place.indices().for_each(|index| self.require_value(&Place::whole(index)));
        self.require_storage(place.local);
        if let Some((_, around)) = place.path.split_last() {
            let around = Place { local: place.local, path: around.to_vec() };
            let gone = self.locals.get(&place.local).is_some_and(|held| held.lacks(&around));
            if gone {
                self.faults.push(BodyFaultKind::NoValue(place.local));
            }
        }
        self.require_ended(self.replaced(place));
        if let Some(held) = self.locals.get_mut(&place.local) {
            held.fill(place);
        }
    }

    /// The value at `place` is handed over. An element of an array whose end acts never leaves
    /// alone, because nothing says which one has left. Nor do the contents of a box as a whole: a
    /// box is never without them. A part of the contents may leave.
    /// REQ-CLEAN-0039, REQ-STD-0021, REQ-STD-0023
    fn hand_over(&mut self, place: &Place) {
        let mut parts = place.path.iter().map(|projection| &projection.part);
        let stays = parts.any(|part| matches!(part, Part::Element { .. }))
            || place.path.last().is_some_and(|last| last.part == Part::Contents);
        if !stays {
            self.leave(place);
        } else if let Some(held) = place.slot(self.body).filter(|held| self.ends.act(*held)) {
            self.faults.push(BodyFaultKind::NotHeldFor(held));
        }
    }

    /// The places that end before a new value is put at `place`.
    /// REQ-CG-0112, REQ-CLEAN-0036, REQ-CLEAN-0089
    pub(super) fn replaced(&self, place: &Place) -> Vec<Ending> {
        let Some(held) = self.locals.get(&place.local) else { return Vec::new() };
        let owns = match place.path.last() {
            Some(projection) => projection.held.holding == Holding::Owned,
            None => self.body.local(place.local).is_some_and(|local| local.role != Some(Role::Abs)),
        };
        if owns { self.ends.left_at(place, held) } else { Vec::new() }
    }

    /// The parts that the end of what lies at `place` ends, where some of its parts have left;
    /// `None` when all of them are there, or the value itself is not.
    /// REQ-CG-0112, REQ-CLEAN-0019
    pub(super) fn parts_of_end(&self, place: &Place) -> Option<Vec<Ending>> {
        let held = self.locals.get(&place.local)?;
        let in_parts = !held.is_whole(place) && !held.lacks(place);
        in_parts.then(|| self.ends.left_at(place, held))
    }

    /// The places that `local` still owns and that have to end before its storage does.
    /// REQ-CG-0112
    pub(super) fn owned_by(&self, local: LocalId) -> Vec<Ending> {
        let role = self.body.local(local).and_then(|local| local.role.clone());
        let owns = matches!(role, Some(Role::Erg | Role::Dat));
        match self.locals.get(&local).filter(|_| owns) {
            Some(held) => self.ends.left_at(&Place::whole(local), held),
            None => Vec::new(),
        }
    }

    fn leave(&mut self, place: &Place) {
        if let Some(held) = self.locals.get_mut(&place.local) {
            held.leave(place);
        }
    }

    /// Nothing of `left` may still have to end.
    fn require_ended(&mut self, left: Vec<Ending>) {
        if let Some(left) = left.into_iter().next() {
            self.faults.push(BodyFaultKind::StillHeld(left.into_place()));
        }
    }

    /// The box at `place` is there, a part of its contents has left, and nothing that is still in
    /// it has to end.
    /// REQ-CG-0115
    fn require_emptied(&mut self, place: &Place) {
        place.indices().for_each(|index| self.require_value(&Place::whole(index)));
        self.require_storage(place.local);
        let Some(mut left) = self.parts_of_end(place) else {
            self.faults.push(BodyFaultKind::NoValue(place.local));
            return;
        };
        match left.pop() {
            Some(Ending::Block(_)) => self.require_ended(left),
            _ => self.faults.push(BodyFaultKind::NoValue(place.local)),
        }
    }

    /// An owner has ended or has left, and what was lent is whole.
    fn require_nothing_left(&mut self, local: LocalId) {
        self.require_ended(self.owned_by(local));
        if self.body.local(local).is_some_and(|local| local.role == Some(Role::Ins))
            && self.locals.get(&local).is_some_and(|held| !held.left.is_empty())
        {
            self.faults.push(BodyFaultKind::NoValue(local));
        }
    }

    /// Storage that is missing is reported once: the walk goes on as if it were there and empty.
    fn require_storage(&mut self, local: LocalId) {
        if let Entry::Vacant(missing) = self.locals.entry(local) {
            missing.insert(Held::nothing());
            self.faults.push(BodyFaultKind::NoStorage(local));
        }
    }

    fn require_value(&mut self, place: &Place) {
        for local in place.indices() {
            self.require_value(&Place::whole(local));
        }
        match self.locals.get(&place.local) {
            None => {
                self.faults.push(BodyFaultKind::NoStorage(place.local));
                self.locals.insert(place.local, Held::default());
            }
            Some(held) if !held.is_whole(place) => {
                self.faults.push(BodyFaultKind::NoValue(place.local));
            }
            Some(held) if !held.is_reached(place) => {
                self.faults.push(BodyFaultKind::UnknownVariant(place.local));
            }
            Some(_) => {}
        }
    }

    /// Reports what this path brings to a block that begins with `entry` and another path does not.
    /// A view has nothing to end, so the paths agree on it whether they made it or not.
    /// REQ-CG-0103, REQ-CG-0112, REQ-CLEAN-0024
    pub(super) fn differing(&mut self, arriving: &Locals, entry: &Locals) {
        for (local, held) in arriving {
            let whole = Place::whole(*local);
            let observes =
                self.body.local(*local).is_some_and(|local| local.role == Some(Role::Abs));
            match entry.get(local) {
                None => self.faults.push(BodyFaultKind::StorageDiffers(*local)),
                Some(_) if observes => {}
                Some(met) => {
                    let met = self.ends.left_at(&whole, &held.known_as(met));
                    if met != self.ends.left_at(&whole, held) {
                        self.faults.push(BodyFaultKind::HoldingDiffers(*local));
                    }
                }
            }
        }
    }
}
