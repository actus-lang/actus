//! Which arena a binding has on each path of a branch, and where the paths meet (ADR-0030).
//!
//! An owner may have another arena on each path that arrives, and a value may lie in another one.
//! After the join the owner has one arena again, which carries the arenas that it had on the
//! paths: what lies in one of these ends as soon as an owner that may have it does.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::EndedArenas;
use crate::ast::NodeId;
use crate::semantic::analyzer::Analyzer;

/// The arenas that a joined one depends on, after paths that differ: it ends with each of them.
/// An arena of an owner has the name of that owner; one without a name is lent by the caller.
pub(crate) type ArenaParts = BTreeMap<usize, Option<String>>;

/// Who has an arena on a path.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Carrier {
    Owner(usize),
    /// The caller, which lent this arena.
    Lent(usize),
    /// The value of the conditional, which took this arena from the owner of this name.
    Given(usize, String),
}

/// Where a value lies: with one of these owners, or in an arena that can have ended with the owner
/// of this name.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Lies {
    pub(super) carriers: BTreeSet<Carrier>,
    pub(super) ended: Option<String>,
}

impl Lies {
    pub(super) fn or(mut self, other: Self) -> Self {
        self.carriers.extend(other.carriers);
        Self { carriers: self.carriers, ended: self.ended.or(other.ended) }
    }
}

/// A value whose place is followed along a path.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PlacedValue {
    /// The value of this binding.
    Now(usize),
    /// The value that this binding had when the innermost loop began its turn, if it lay in this
    /// arena there, on the paths that keep it.
    AtTurn(usize, usize),
}

impl PlacedValue {
    /// Whether this is what the binding `index` had when the turn began.
    pub(in crate::semantic) fn is_kept_by(self, index: usize) -> bool {
        matches!(self, Self::AtTurn(kept, _) if kept == index)
    }
}

/// The arenas of the bindings on one path.
#[derive(Clone)]
pub(crate) struct ArenaPath {
    pub(super) held: BTreeMap<usize, usize>,
    /// The arena of each value that is kept from the start of the turn of the innermost loop.
    pub(super) turn_places: BTreeMap<PlacedValue, usize>,
    fields: BTreeMap<(usize, String), usize>,
    parts: BTreeMap<usize, ArenaParts>,
    ended: EndedArenas,
    /// The owners of an arena that have it where the path ends.
    owners: BTreeSet<usize>,
    /// The arenas that an owner has or had, each with the first one, live or not.
    owned: BTreeMap<usize, usize>,
    /// The arenas that the value of the path lies in or brings along.
    given: BTreeSet<usize>,
    /// The arenas that exist on this path alone.
    made: Range<usize>,
}

/// The paths of a branch, from what the bindings had before it.
pub(in crate::semantic) struct ArenaBranches {
    pub(super) before: ArenaPath,
    pub(super) bindings: usize,
    pub(super) next_arena: usize,
    pub(super) reached: Vec<ArenaPath>,
}

impl Analyzer {
    /// The arenas of the bindings where the path ends that made the arenas from `first` on.
    pub(super) fn arena_path(&self, first: usize, given: BTreeSet<usize>) -> ArenaPath {
        let held = self.binding_arena_provenance.clone();
        let owns = |index: &usize| {
            self.is_arena_owner(*index) && self.model.bindings[*index].ownership.is_live()
        };
        let owners = held.iter().rev().filter(|(index, _)| self.is_arena_owner(**index));
        let owned = owners.map(|(index, arena)| (*arena, *index));
        ArenaPath {
            owners: held.keys().copied().filter(owns).collect(),
            owned: owned.collect(),
            held,
            fields: self.field_arena_provenance.clone(),
            parts: self.arena_parts.clone(),
            ended: self.ended_arenas.clone(),
            turn_places: self.turn_places.clone(),
            given,
            made: first..self.next_arena_id,
        }
    }

    fn take_arena_path(&mut self, path: &ArenaPath) {
        self.binding_arena_provenance.clone_from(&path.held);
        self.field_arena_provenance.clone_from(&path.fields);
        self.arena_parts.clone_from(&path.parts);
        self.ended_arenas.clone_from(&path.ended);
        self.turn_places.clone_from(&path.turn_places);
    }

    pub(in crate::semantic) fn fork_arenas(&self) -> ArenaBranches {
        ArenaBranches {
            before: self.arena_path(self.next_arena_id, BTreeSet::new()),
            bindings: self.model.bindings.len(),
            next_arena: self.next_arena_id,
            reached: Vec::new(),
        }
    }

    /// Ends a path, whose value brings the arenas `given`, and starts the next one. A path that
    /// `leaves` does not arrive at the join.
    pub(in crate::semantic) fn end_arena_path(
        &mut self,
        branches: &mut ArenaBranches,
        leaves: bool,
        given: &BTreeSet<usize>,
    ) {
        if !leaves {
            branches.reached.push(self.arena_path(branches.next_arena, given.clone()));
        }
        branches.next_arena = self.next_arena_id;
        self.take_arena_path(&branches.before);
    }

    /// The path that skips the operand of `&&` or `||`, beside the one that evaluated it.
    pub(in crate::semantic) fn join_skipped_arenas(&mut self, mut branches: ArenaBranches) {
        let acted = self.arena_path(branches.next_arena, BTreeSet::new());
        branches.reached = vec![branches.before.clone(), acted];
        self.join_arenas(branches, None);
    }

    /// Joins the paths, once the states of the bindings are joined: an arena lives on only if it
    /// has a living owner on every path that arrives. `value` is the conditional whose value the
    /// paths gave.
    /// REQ-CLEAN-0099
    pub(in crate::semantic) fn join_arenas(
        &mut self,
        branches: ArenaBranches,
        value: Option<NodeId>,
    ) {
        let ArenaBranches { before, bindings, reached: mut paths, .. } = branches;
        if paths.is_empty() {
            self.take_arena_path(&before);
            return;
        }
        self.keep_joined_owners(&mut paths, bindings);
        let mut values = self.placed_values(&paths, bindings);
        values.extend(before.turn_places.keys());
        values.retain(|value| {
            paths.iter().any(|path| path.place_of(*value) != paths[0].place_of(*value))
        });
        let places = values.into_iter().map(|value| {
            let places = paths.iter().map(|path| self.lies_on_path(path, path.place_of(value)));
            (value, places.reduce(Lies::or).unwrap_or_default())
        });
        let places = places.collect::<Vec<_>>();
        let given = self.join_owners(&paths, &before, bindings);
        for (value, lies) in places {
            self.settle_value(value, &lies, given);
        }
        if let (Some(arena), Some(value)) = (given, value) {
            self.give_conditional_arena(value, arena);
        }
    }

    /// The values that lie in an arena on one of `paths`, of the bindings that were declared before
    /// a branch or a loop. Any other value lies in no arena on every path, so the join has nothing
    /// to say of it.
    pub(super) fn placed_values<'p>(
        &self,
        paths: impl IntoIterator<Item = &'p ArenaPath>,
        bindings: usize,
    ) -> Vec<PlacedValue> {
        let held = bindings_with_arena(paths, bindings).into_iter();
        held.filter(|index| !self.is_arena_owner(*index)).map(PlacedValue::Now).collect()
    }

    /// An owner has its arena after the join only if it is one there: one that a path moved away
    /// was released on the others.
    pub(super) fn keep_joined_owners(&self, paths: &mut [ArenaPath], bindings: usize) {
        let live = |owner: &usize| self.model.bindings[*owner].ownership.is_live();
        for path in paths {
            path.owners.retain(|owner| *owner < bindings && live(owner));
        }
    }

    /// Joins the arenas of the owners. Returns the new arena of the value of the conditional, if
    /// it has one.
    pub(super) fn join_owners(
        &mut self,
        paths: &[ArenaPath],
        before: &ArenaPath,
        bindings: usize,
    ) -> Option<usize> {
        self.keep_facts_of_paths(paths);
        for index in bindings_with_arena(paths, bindings) {
            if self.is_arena_owner(index) && paths.iter().any(|path| path.differs(index, &paths[0]))
            {
                let arena = self.new_arena(self.binding_scope_depth[&index]);
                self.binding_arena_provenance.insert(index, arena);
            }
        }
        let given = self.new_given_arena(paths);
        self.join_owned_arenas(before, paths, given);
        given
    }

    /// What holds after every one of `paths`, whichever was taken.
    fn keep_facts_of_paths(&mut self, paths: &[ArenaPath]) {
        self.binding_arena_provenance.clear();
        self.arena_parts.clear();
        self.ended_arenas.clear();
        self.turn_places.clear();
        for path in paths {
            self.binding_arena_provenance.extend(&path.held);
            self.turn_places.extend(&path.turn_places);
            self.arena_parts.extend(path.parts.clone());
            self.ended_arenas.extend(path.ended.clone());
        }
        let same = |(index, field): &(usize, String), arena: &usize| {
            let key = (*index, field.clone());
            paths.iter().all(|path| {
                path.fields.get(&key) == Some(arena)
                    && path.held.get(index) == paths[0].held.get(index)
            })
        };
        self.field_arena_provenance = paths[0].fields.clone();
        self.field_arena_provenance.retain(|key, arena| same(key, arena));
    }

    /// The `value` lives if it lies with a living owner on every path that
    /// arrives, and ends with each of these owners. `given` is the arena of the value of the
    /// conditional, if that is a new one.
    pub(super) fn settle_value(&mut self, value: PlacedValue, lies: &Lies, given: Option<usize>) {
        let parts = self.arenas_of_carriers(&lies.carriers, given);
        let arena = match (parts.first_key_value(), &lies.ended) {
            (None, None) => {
                match value {
                    PlacedValue::Now(index) => self.binding_arena_provenance.remove(&index),
                    PlacedValue::AtTurn(..) => self.turn_places.remove(&value),
                };
                return;
            }
            (Some((arena, _)), None) if parts.len() == 1 => *arena,
            (_, ended) => {
                let depth = parts.keys().filter_map(|arena| self.arena_scope_depth.get(arena));
                let joined = self.new_arena(depth.copied().max().unwrap_or(0));
                self.ended_arenas.extend(ended.clone().map(|owner| (joined, owner)));
                self.arena_parts.insert(joined, parts);
                joined
            }
        };
        match value {
            PlacedValue::Now(index) => self.binding_arena_provenance.insert(index, arena),
            PlacedValue::AtTurn(..) => self.turn_places.insert(value, arena),
        };
    }

    /// The arenas that `carriers` have after the join.
    fn arenas_of_carriers(&self, carriers: &BTreeSet<Carrier>, given: Option<usize>) -> ArenaParts {
        let arena = |carrier: &Carrier| match carrier {
            Carrier::Owner(owner) => {
                let name = self.model.bindings[*owner].name.clone();
                (self.binding_arena_provenance[owner], Some(name))
            }
            Carrier::Lent(arena) => (*arena, None),
            Carrier::Given(arena, owner) => (given.unwrap_or(*arena), Some(owner.clone())),
        };
        carriers.iter().map(arena).collect()
    }

    /// Where a value of `arena` lies where `path` ends; without one it lies in no arena.
    pub(super) fn lies_on_path(&self, path: &ArenaPath, arena: Option<&usize>) -> Lies {
        let Some(arena) = arena else { return Lies::default() };
        match path.owners_of(*arena) {
            Some(carriers) => Lies { carriers, ended: None },
            None if path.given.contains(arena) => {
                let given = Carrier::Given(*arena, self.owner_name(path, *arena));
                Lies { carriers: BTreeSet::from([given]), ended: None }
            }
            None => Lies { ended: Some(self.owner_name(path, *arena)), ..Lies::default() },
        }
    }

    /// The name of the first owner that had `arena` on `path`.
    fn owner_name(&self, path: &ArenaPath, arena: usize) -> String {
        let owner = path.owned.get(&arena).map(|owner| self.model.bindings[*owner].name.clone());
        let ended = path.ended.get(&arena).cloned();
        let part =
            || path.parts.get(&arena).and_then(|parts| parts.values().flatten().next().cloned());
        ended.or(owner).or_else(part).unwrap_or_default()
    }

    pub(in crate::semantic) fn new_arena(&mut self, depth: usize) -> usize {
        let arena = self.next_arena_id;
        self.next_arena_id += 1;
        self.arena_scope_depth.insert(arena, depth);
        arena
    }

    /// The new arena that the value of a conditional has where its paths take different ones from
    /// their owners, or only some take one and the others give one of their own.
    fn new_given_arena(&mut self, paths: &[ArenaPath]) -> Option<usize> {
        let taken = |path: &ArenaPath| {
            path.given.iter().all(|arena| path.owners_of(*arena).is_none()) && path.given.len() < 2
        };
        let same = paths.iter().all(|path| path.given == paths[0].given);
        let given = paths.iter().flat_map(|path| &path.given);
        let depth = given.filter_map(|arena| self.arena_scope_depth.get(arena)).copied().max()?;
        (!same && paths.iter().all(taken)).then(|| self.new_arena(depth))
    }

    /// Finds, for each arena that had an owner, who has it after the join.
    fn join_owned_arenas(&mut self, before: &ArenaPath, paths: &[ArenaPath], given: Option<usize>) {
        let carried = before.parts.keys();
        let owned = paths.iter().chain([before]).flat_map(|path| path.owned.keys());
        for arena in owned.chain(carried).copied().collect::<BTreeSet<_>>() {
            let exists = |path: &&ArenaPath| arena < before.made.end || path.made.contains(&arena);
            let places = paths.iter().filter(exists);
            let places = places.map(|path| self.lies_on_path(path, Some(&arena)));
            let lies = places.reduce(Lies::or).unwrap_or_default();
            if let Some(owner) = lies.ended {
                self.ended_arenas.entry(arena).or_insert(owner);
            }
            let parts = self.arenas_of_carriers(&lies.carriers, given);
            match parts.keys().all(|part| *part == arena) {
                true => self.arena_parts.remove(&arena),
                false => self.arena_parts.insert(arena, parts),
            };
        }
    }

    /// Whether what lies in `place` lies in `arena`, on some path.
    pub(in crate::semantic) fn lies_in_arena(&self, place: usize, arena: usize) -> bool {
        let parts = self.arena_parts.get(&place).into_iter().flat_map(BTreeMap::keys);
        place == arena
            || parts.into_iter().any(|part| *part != place && self.lies_in_arena(*part, arena))
    }
}

/// The bindings below `bindings` that have an arena, or a value that lies in one, on one of
/// `paths`.
fn bindings_with_arena<'p>(
    paths: impl IntoIterator<Item = &'p ArenaPath>,
    bindings: usize,
) -> BTreeSet<usize> {
    let held = paths.into_iter().flat_map(|path| path.held.range(..bindings));
    held.map(|(index, _)| *index).collect()
}

impl ArenaPath {
    /// Whether the binding `index` has another arena than on the path `other`.
    pub(super) fn differs(&self, index: usize, other: &Self) -> bool {
        self.held.get(&index) != other.held.get(&index)
    }

    pub(super) fn place_of(&self, value: PlacedValue) -> Option<&usize> {
        match value {
            PlacedValue::Now(index) => self.held.get(&index),
            PlacedValue::AtTurn(..) => self.turn_places.get(&value),
        }
    }

    /// Who has `arena` on this path, more than one where paths met before. `None` when it can be
    /// without an owner.
    fn owners_of(&self, arena: usize) -> Option<BTreeSet<Carrier>> {
        if self.ended.contains_key(&arena) {
            return None;
        }
        let Some(parts) = self.parts.get(&arena) else { return self.owner_of(arena) };
        let owners = parts.keys().map(|part| match *part == arena {
            true => self.owner_of(arena),
            false => self.owners_of(*part),
        });
        Some(owners.collect::<Option<Vec<_>>>()?.into_iter().flatten().collect())
    }

    fn owner_of(&self, arena: usize) -> Option<BTreeSet<Carrier>> {
        let owner = self.owners.iter().find(|owner| self.held.get(owner) == Some(&arena));
        match (owner, self.owned.contains_key(&arena)) {
            (Some(owner), _) => Some(BTreeSet::from([Carrier::Owner(*owner)])),
            (None, false) => Some(BTreeSet::from([Carrier::Lent(arena)])),
            (None, true) => None,
        }
    }
}
