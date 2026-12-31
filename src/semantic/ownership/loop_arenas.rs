//! Where the values that lie in arenas are after the turns of a loop (ADR-0030).
//!
//! A turn can place a value in another arena, or end the one that it lies in. What a later turn
//! finds is what the turns before it left, so the places of a value are found by following the
//! paths of a turn until nothing is added.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use super::arena_paths::{ArenaBranches, ArenaPath, Carrier, Lies, PlacedValue};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

/// The arenas of the bindings on the paths of a loop: before it, where a turn starts the next one,
/// and at each `break`.
pub(crate) struct LoopArenas {
    before: ArenaPath,
    bindings: usize,
    /// The arenas that the bindings owned, or had on loan, before the loop.
    starts: BTreeSet<usize>,
    next_arena: usize,
    turns: Vec<ArenaPath>,
    breaks: Vec<ArenaPath>,
    reads: RefCell<Vec<TurnRead>>,
}

/// A read of a value that the turn of a loop found where it began.
struct TurnRead {
    index: usize,
    span: SourceSpan,
    /// Of the arenas that the value can have lain in where the turn began, those that ended before
    /// the read, each with the name of its owner.
    ended: BTreeMap<usize, String>,
}

impl LoopArenas {
    /// The arena at the start of a turn that `carrier` stands for.
    fn start_of(&self, carrier: &Carrier) -> usize {
        match carrier {
            Carrier::Owner(owner) => self.before.held[owner],
            Carrier::Lent(arena) | Carrier::Given(arena, _) => *arena,
        }
    }

    /// The owner that an arena ended with before `read`, for a value that lies at `lies` where the
    /// turn begins.
    fn ended_for(&self, read: &TurnRead, lies: &Lies) -> Option<String> {
        let ended =
            lies.carriers.iter().find_map(|carrier| read.ended.get(&self.start_of(carrier)));
        lies.ended.as_ref().or(ended).cloned()
    }
}

impl Analyzer {
    pub(in crate::semantic) fn enter_loop_arenas(&mut self) {
        let ArenaBranches { before, bindings, next_arena, .. } = self.fork_arenas();
        let holders = before.held.iter().filter(|(index, _)| self.binding_holds_arena(**index));
        let starts = holders.map(|(_, arena)| *arena).collect::<BTreeSet<_>>();
        self.turn_places = BTreeMap::new();
        // Without an arena before the loop, no turn finds a value in one. A turn reads only the
        // bindings that are in scope.
        let read = if starts.is_empty() { BTreeSet::new() } else { self.open_binding_indices() };
        for index in read {
            if !self.is_arena_owner(index) && !self.binding_is_scalar(index) {
                let kept = starts.iter().map(|arena| (PlacedValue::AtTurn(index, *arena), *arena));
                self.turn_places.extend(kept);
            }
        }
        let (turns, breaks, reads) = Default::default();
        self.loop_arenas.push(LoopArenas {
            before,
            bindings,
            starts,
            next_arena,
            turns,
            breaks,
            reads,
        });
    }

    /// Ends the path of a turn of the innermost loop: at a `break`, or where the next turn starts.
    pub(in crate::semantic) fn end_turn_arenas(&mut self, is_break: bool) {
        let Some(first) = self.loop_arenas.last().map(|arenas| arenas.next_arena) else { return };
        let path = self.arena_path(first, BTreeSet::new());
        let Some(arenas) = self.loop_arenas.last_mut() else { return };
        match is_break {
            true => arenas.breaks.push(path),
            false => arenas.turns.push(path),
        }
    }

    /// Joins the arenas on the paths out of a loop, `normal_exit` when it also ends by itself.
    /// REQ-CLEAN-0099
    pub(in crate::semantic) fn join_loop_arenas(
        &mut self,
        mut arenas: LoopArenas,
        normal_exit: bool,
    ) -> Result<(), SemanticError> {
        self.reject_reads_of_ended_arenas(&arenas)?;
        if !normal_exit && arenas.breaks.is_empty() {
            return Ok(());
        }
        self.keep_joined_owners(&mut arenas.breaks, arenas.bindings);
        let paths = arenas.turns.iter().chain(&arenas.breaks).chain([&arenas.before]);
        let mut values = self.placed_values(paths, arenas.bindings);
        values.extend(arenas.before.turn_places.keys());
        let place = |value| (value, self.place_after_loop(value, &arenas, normal_exit));
        let places = values.into_iter().map(place);
        let places = places.collect::<Vec<_>>();
        let LoopArenas { before, bindings, turns, breaks, .. } = arenas;
        let mut paths = [turns, breaks].concat();
        paths.extend(normal_exit.then(|| before.clone()));
        self.join_owners(&paths, &before, bindings);
        // What the turns kept is no fact of the turn of an enclosing loop.
        self.turn_places.clear();
        for (value, lies) in places {
            self.settle_value(value, &lies, None);
        }
        Ok(())
    }

    /// Keeps the read of the value of the binding `index` at `span`, if the turn of the innermost
    /// loop found it where it began: an earlier turn can have placed it elsewhere.
    pub(super) fn note_turn_read(&self, index: usize, span: SourceSpan) {
        let Some(arenas) = self.loop_arenas.last() else { return };
        let kept = self.turn_places.iter().filter(|(value, _)| value.is_kept_by(index));
        let mut kept = kept.peekable();
        if kept.peek().is_some() {
            let ended = kept.filter_map(|(value, place)| match value {
                PlacedValue::AtTurn(_, start) => Some((*start, self.released_arena(*place)?)),
                PlacedValue::Now(_) => None,
            });
            arenas.reads.borrow_mut().push(TurnRead { index, span, ended: ended.collect() });
        }
    }

    /// Rejects a read in a turn of a loop of a value whose arena an earlier turn ended, or this one
    /// before the read. A value that a turn of an enclosing loop found is read by that one too.
    /// REQ-CLEAN-0068, REQ-CLEAN-0099
    fn reject_reads_of_ended_arenas(&self, arenas: &LoopArenas) -> Result<(), SemanticError> {
        for read in arenas.reads.borrow().iter() {
            let lies = self.place_at_turn(PlacedValue::Now(read.index), arenas);
            if let Some(arena) = arenas.ended_for(read, &lies) {
                let reference = self.model.bindings[read.index].name.clone();
                let kind = SemanticErrorKind::ArenaReferenceReleased { arena, reference };
                return Err(SemanticError { kind, span: read.span });
            }
            let outer = arenas.before.turn_places.keys();
            let mut outer = outer.filter(|value| value.is_kept_by(read.index)).peekable();
            if let (Some(enclosing), Some(_)) = (self.loop_arenas.last(), outer.peek()) {
                let ended = outer.filter_map(|value| match value {
                    PlacedValue::AtTurn(_, start) => {
                        let lies = self.place_at_turn(*value, arenas);
                        Some((*start, arenas.ended_for(read, &lies)?))
                    }
                    PlacedValue::Now(_) => None,
                });
                let read = TurnRead { ended: ended.collect(), ..*read };
                enclosing.reads.borrow_mut().push(read);
            }
        }
        Ok(())
    }

    /// Where `value` can lie where a turn of the loop begins, or the loop ends by itself.
    fn place_at_turn(&self, value: PlacedValue, arenas: &LoopArenas) -> Lies {
        let mut lies = self.lies_on_path(&arenas.before, arenas.before.place_of(value));
        loop {
            let turns = arenas.turns.iter();
            let turned = turns.map(|turn| self.place_after_turn(value, &lies, arenas, turn));
            let next = turned.fold(lies.clone(), Lies::or);
            if next == lies {
                return lies;
            }
            lies = next;
        }
    }

    /// Where `value` can lie after the loop.
    fn place_after_loop(&self, value: PlacedValue, arenas: &LoopArenas, normal_exit: bool) -> Lies {
        let lies = self.place_at_turn(value, arenas);
        let breaks = arenas.breaks.iter();
        let left = breaks.map(|path| self.place_after_turn(value, &lies, arenas, path));
        left.fold(if normal_exit { lies.clone() } else { Lies::default() }, Lies::or)
    }

    /// Where `value`, which lies at `lies` where a turn starts, is where the path `turn` of it
    /// ends: where the turn placed it, or where it was, with the owner that has that arena now.
    fn place_after_turn(
        &self,
        value: PlacedValue,
        lies: &Lies,
        arenas: &LoopArenas,
        turn: &ArenaPath,
    ) -> Lies {
        let (index, given) = match value {
            PlacedValue::Now(index) => (index, self.lies_on_path(turn, turn.held.get(&index))),
            PlacedValue::AtTurn(index, _) => (index, Lies::default()),
        };
        let kept = lies.carriers.iter().map(|carrier| {
            let start = arenas.start_of(carrier);
            match arenas.starts.contains(&start) {
                true => self.lies_on_path(turn, turn.place_of(PlacedValue::AtTurn(index, start))),
                false => Lies { carriers: BTreeSet::from([carrier.clone()]), ended: None },
            }
        });
        let keeps = turn.turn_places.keys().any(|value| value.is_kept_by(index));
        let ended = lies.ended.clone().filter(|_| keeps);
        let ended = Lies { ended, ..Lies::default() };
        kept.fold(given, Lies::or).or(ended)
    }
}
