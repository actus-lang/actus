//! The views that a place outside a loop keeps when a turn of the loop ends
//! (ADR-0046 2.3). The body is analysed once, so a view that one turn leaves
//! in such a place has to hold for the next turn and after the loop.
//!
//! What a place holds where a turn begins is what it held before the loop or
//! what a turn left in it, so it is known when the whole body was analysed.
//! In the body it is written `OriginRoot::Carried`; a check that depends on it
//! waits for the end of the loop.

use std::collections::BTreeSet;

use crate::ast::{Block, Expr, Role, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::views::{HeldViews, union};
use crate::semantic::views::{Origin, OriginRoot};

/// The borrows that the body of a loop makes for places outside it, and what these places hold.
pub(crate) struct LoopViews {
    /// The first borrow that the body can have made.
    first: usize,
    /// The borrows that are live where the body starts its next turn.
    carried: Vec<usize>,
    /// The borrows that are live where the body leaves the loop.
    broken: Vec<usize>,
    /// What the places hold where the loop is entered.
    entry: HeldViews,
    /// What they hold at each path to the next turn.
    turns: Vec<HeldViews>,
    /// What they hold at each path that leaves the loop for what comes after it.
    breaks: Vec<HeldViews>,
    /// The checks that wait for what the places hold where a turn begins.
    waiting: Vec<(Origin, WaitingCheck)>,
}

/// A check of a value that may hold what a place outside the loop does where a turn begins.
pub(in crate::semantic) enum WaitingCheck {
    /// The binding keeps the value.
    Held { binding: usize, value: Expr },
    /// The value leaves the verb.
    Escaping { value: Expr },
    /// The value is stored in the participant, which the caller lent, as one of the type `stored`.
    Lent { participant: usize, value: Expr, stored: Option<TypeName> },
    /// The value is the view that the verb returns.
    Returned { value: Expr },
    /// The binding `holder`, which was declared outside the loop, holds the value while `ended`
    /// ends at `span`.
    Observed { holder: usize, ended: Ended, span: SourceSpan },
}

/// What ends in the body of a loop, so that no view may observe it any more.
#[derive(Clone)]
pub(in crate::semantic) enum Ended {
    /// The part of the binding at `path` is handed over, the whole binding for the empty path.
    HandedOver { owner: usize, path: String },
    /// The arena `arena` ends with its owner, or with the value that its owner holds; the
    /// bindings `placed` lie in it there.
    Arena { arena: usize, owner: usize, placed: BTreeSet<usize> },
}

impl Analyzer {
    pub(super) fn enter_loop_views(&mut self) {
        let level = self.loop_views.len();
        let mut entry = HeldViews::new();
        for binding in self.holders_of_views() {
            let held = self.binding_held_views.remove(&binding).unwrap_or_default();
            entry.insert(binding, held.clone());
            let carried = Origin::of(OriginRoot::Carried { level, binding });
            self.binding_held_views.insert(binding, held.with(carried));
        }
        self.loop_views.push(LoopViews {
            first: self.next_borrow_id,
            carried: Vec::new(),
            broken: Vec::new(),
            entry,
            turns: Vec::new(),
            breaks: Vec::new(),
            waiting: Vec::new(),
        });
    }

    /// The bindings whose value can be given a view: an `abs` binding keeps what it was given.
    fn holders_of_views(&self) -> Vec<usize> {
        let bindings = self.scopes.iter().flat_map(|scope| scope.declaration_indices.iter());
        bindings
            .copied()
            .filter(|index| self.model.bindings[*index].role != Role::Abs)
            .filter(|index| {
                let type_name = self.binding_type_names.get(index);
                type_name.is_none_or(|type_name| self.type_holds_view(type_name))
            })
            .collect()
    }

    /// Keeps a check of a value that holds the carried views `origin` until the innermost loop
    /// was analysed.
    /// REQ-VIEW-0110
    pub(in crate::semantic) fn wait_for_loop(&mut self, origin: Origin, check: WaitingCheck) {
        let views = self.loop_views.last_mut().expect("a view is carried by a loop");
        views.waiting.push((origin, check));
    }

    /// Judges `ended` against the views that an earlier turn left in the places outside the open
    /// loops: a view of a turn lives until its place is given another value.
    /// REQ-VIEW-0075, REQ-VIEW-0107
    pub(in crate::semantic) fn end_carried(&mut self, ended: &Ended, span: SourceSpan) {
        if self.loop_views.is_empty() {
            return;
        }
        let owner = match ended {
            Ended::HandedOver { owner, .. } | Ended::Arena { owner, .. } => *owner,
        };
        let mut holders = self.open_binding_indices().into_iter().collect::<Vec<_>>();
        holders.sort_unstable();
        for holder in holders {
            if holder == owner || !self.model.bindings[holder].ownership.is_live() {
                continue;
            }
            let held = [self.binding_origins.get(&holder), self.binding_held_views.get(&holder)];
            let carried = held.into_iter().flatten().map(Origin::carried).collect::<Origin>();
            if !carried.is_none() {
                let ended = ended.clone();
                self.wait_for_loop(carried, WaitingCheck::Observed { holder, ended, span });
            }
        }
    }

    /// Rejects the end of `ended` at `span` when a view of `origin`, which `holder` holds there,
    /// observes it.
    /// REQ-VIEW-0075, REQ-VIEW-0107
    fn reject_observed_end(
        &self,
        origin: &Origin,
        (holder, ended): (usize, Ended),
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let name = |index: usize| self.model.bindings[index].name.clone();
        let kind = match ended {
            Ended::HandedOver { owner, path } if origin.views_part(owner, &path) => {
                let borrow_ids = self.blocking_borrow_ids(owner);
                SemanticErrorKind::MoveFrozen { name: name(owner), borrow_ids }
            }
            Ended::Arena { arena, owner, placed }
                if origin
                    .bindings()
                    .iter()
                    .any(|index| placed.contains(index) || self.is_placed_in(*index, arena)) =>
            {
                SemanticErrorKind::ArenaReferenceLive {
                    arena: name(owner),
                    reference: name(holder),
                }
            }
            _ => return Ok(()),
        };
        Err(SemanticError { kind, span })
    }

    /// The views that places outside the innermost loop keep here.
    fn views_kept_outside(&self) -> Vec<usize> {
        let (Some(views), Some(boundary)) = (self.loop_views.last(), self.loop_boundaries.last())
        else {
            return Vec::new();
        };
        let held = self.holder_borrow_ids.intersection(&self.active_borrow_ids).copied();
        let outside = |id: &usize| self.model.borrows[*id].scope_depth <= *boundary;
        let mut kept = held.filter(|id| *id >= views.first && outside(id)).collect::<Vec<_>>();
        kept.sort_unstable();
        kept
    }

    /// Records the views that live on into the next turn of the innermost
    /// loop, at a `continue` and at the end of its body.
    pub(in crate::semantic::analyzer) fn carry_loop_views(&mut self) {
        let (kept, held) = (self.views_kept_outside(), self.binding_held_views.clone());
        if let Some(views) = self.loop_views.last_mut() {
            views.carried.extend(kept);
            views.turns.push(held);
        }
    }

    /// Records the views that live on after the innermost loop, at a `break`.
    pub(super) fn break_loop_views(&mut self) {
        let (kept, held) = (self.views_kept_outside(), self.binding_held_views.clone());
        if let Some(views) = self.loop_views.last_mut() {
            views.broken.extend(kept);
            views.breaks.push(held);
        }
    }

    /// Ends the analysis of the body of the innermost loop: what each place outside it holds
    /// where a turn begins is known, the checks that waited for it run, and the places hold
    /// after the loop what a path out of it leaves in them. `normal_exit` holds for a `for`,
    /// which also ends where a turn would begin.
    /// REQ-VIEW-0110
    pub(super) fn leave_loop_views(
        &mut self,
        normal_exit: bool,
    ) -> Result<LoopViews, SemanticError> {
        let mut views = self.loop_views.pop().expect("a loop is entered before it is left");
        let level = self.loop_views.len();
        let head = views.head(level);
        for (origin, check) in std::mem::take(&mut views.waiting) {
            let first = self.next_borrow_id;
            self.run_waiting_check(&origin.in_every_turn(level, &head), check)?;
            views.carried.extend(first..self.next_borrow_id);
        }
        let breaks = views.breaks.iter().map(|held| views.in_every_turn(held, level, &head));
        let mut exits = breaks.collect::<Vec<_>>();
        if normal_exit || exits.is_empty() {
            exits.push(head);
        }
        let held = union(exits);
        for binding in views.entry.keys() {
            self.binding_held_views.insert(*binding, held[binding].clone());
        }
        Ok(views)
    }

    fn run_waiting_check(
        &mut self,
        origin: &Origin,
        check: WaitingCheck,
    ) -> Result<(), SemanticError> {
        if !origin.carried().is_none() {
            // An outer loop carries a part of it, so the whole is known at the end of that one.
            self.wait_for_loop(origin.clone(), check);
            return Ok(());
        }
        match check {
            WaitingCheck::Held { binding, value } => {
                // A binding of the body ends with the turn, and the place that carries the
                // view keeps its source frozen.
                let depth = self.loop_boundaries.last().expect("the loop is open") + 1;
                if self.binding_scope_depth[&binding] >= depth {
                    return Ok(());
                }
                self.hold_views_in_binding(binding, origin, &value)
            }
            WaitingCheck::Escaping { value } => self.reject_escaping_origin(origin, &value),
            WaitingCheck::Lent { participant, value, stored } => {
                self.reject_origin_left_in(participant, origin, (&value, stored.as_ref()))
            }
            WaitingCheck::Returned { value } => self.validate_returned_origin(origin, &value),
            WaitingCheck::Observed { holder, ended, span } => {
                self.reject_observed_end(origin, (holder, ended), span)
            }
        }
    }

    /// A participant that a view of an earlier turn observes is frozen in the whole body, so no
    /// statement of it changes the participant.
    /// REQ-VIEW-0107
    pub(super) fn reject_changes_of_carried_views(
        &self,
        body: &Block,
        views: &LoopViews,
    ) -> Result<(), SemanticError> {
        for id in &views.carried {
            let name = &self.model.borrows[*id].owner;
            if let Some(span) = body.first_change(name) {
                let kind =
                    SemanticErrorKind::MutateFrozen { name: name.clone(), borrow_ids: vec![*id] };
                return Err(SemanticError { kind, span });
            }
        }
        Ok(())
    }

    /// Gives back the freezes of the views that a path out of the loop keeps. The analysis of a
    /// branch that leaves ends them for the path that stays.
    /// REQ-VIEW-0107
    pub(super) fn keep_loop_views(&mut self, views: LoopViews, span: SourceSpan) {
        for id in views.carried.into_iter().chain(views.broken) {
            self.active_borrow_ids.insert(id);
            self.holder_borrow_ids.insert(id);
        }
        self.refreeze_holder_borrows(span);
    }
}

impl LoopViews {
    /// What each place holds where a turn begins: what it held before the loop and what any
    /// turn leaves in it.
    /// REQ-VIEW-0110
    fn head(&self, level: usize) -> HeldViews {
        let mut head = self.entry.clone();
        loop {
            let turns = self.turns.iter().map(|held| self.in_every_turn(held, level, &head));
            let next = union(turns.chain([self.entry.clone()]));
            if next == head {
                return head;
            }
            head = next;
        }
    }

    /// What the places outside the loop have of `held`, where `head` is what they hold where a
    /// turn of the loop, at `level`, begins.
    fn in_every_turn(&self, held: &HeldViews, level: usize, head: &HeldViews) -> HeldViews {
        let outside = self.entry.keys();
        outside.map(|binding| (*binding, held[binding].in_every_turn(level, head))).collect()
    }
}
