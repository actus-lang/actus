//! The views that a place outside a loop keeps when a turn of the loop ends
//! (ADR-0046 2.3). The body is analysed once, so a view that one turn leaves
//! in such a place has to hold for the next turn and after the loop.

use crate::ast::Block;
use crate::lexer::SourceSpan;

use super::super::errors::{SemanticError, SemanticErrorKind};
use super::Analyzer;

/// The borrows that the body of a loop makes for places outside it.
pub(crate) struct LoopViews {
    /// The first borrow that the body can have made.
    first: usize,
    /// The borrows that are live where the body starts its next turn.
    carried: Vec<usize>,
    /// The borrows that are live where the body leaves the loop.
    broken: Vec<usize>,
}

impl Analyzer {
    pub(super) fn enter_loop_views(&mut self) {
        let first = self.next_borrow_id;
        self.loop_views.push(LoopViews { first, carried: Vec::new(), broken: Vec::new() });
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
    pub(super) fn carry_loop_views(&mut self) {
        let kept = self.views_kept_outside();
        if let Some(views) = self.loop_views.last_mut() {
            views.carried.extend(kept);
        }
    }

    /// Records the views that live on after the innermost loop, at a `break`.
    pub(super) fn break_loop_views(&mut self) {
        let kept = self.views_kept_outside();
        if let Some(views) = self.loop_views.last_mut() {
            views.broken.extend(kept);
        }
    }

    pub(super) fn leave_loop_views(&mut self) -> LoopViews {
        self.loop_views.pop().expect("a loop is entered before it is left")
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
