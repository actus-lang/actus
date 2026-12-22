//! What the bindings of a verb hold of views, on the path that is analysed
//! (ADR-0046 2.3).
//!
//! The participants that the views in a binding observe are a fact of the
//! path: an assignment of the whole binding replaces them, and where paths
//! meet, after the branches of an `if`, the arms of a `case` or the right
//! operand of `&&`, the binding may hold what any of them left in it. Loops
//! are joined in `analyzer::loop_views`.

use std::collections::BTreeMap;

use super::origins::Origin;
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;

use crate::semantic::ownership::EndedArenas;

/// What each binding holds of views on one path.
pub(crate) type HeldViews = BTreeMap<usize, Origin>;

/// What the bindings hold on the paths that a branch takes, and the arenas that these end.
pub(in crate::semantic) struct BranchViews {
    before: HeldViews,
    reached: Vec<HeldViews>,
    ended_before: EndedArenas,
    ended_reached: EndedArenas,
    /// The first borrow that the current path can have made.
    first_borrow: usize,
}

impl Analyzer {
    /// Starts the first of several paths.
    pub(in crate::semantic) fn fork_held_views(&self) -> BranchViews {
        BranchViews {
            before: self.binding_held_views.clone(),
            reached: Vec::new(),
            ended_before: self.ended_arenas.clone(),
            ended_reached: self.ended_arenas.clone(),
            first_borrow: self.next_borrow_id,
        }
    }

    /// Ends the path of the branch at `span`, which takes part in the join unless it `leaves`
    /// the verb or the loop, and starts the next one.
    pub(in crate::semantic) fn end_held_views(
        &mut self,
        views: &mut BranchViews,
        leaves: bool,
        span: SourceSpan,
    ) {
        let left = std::mem::replace(&mut self.binding_held_views, views.before.clone());
        let ended = std::mem::replace(&mut self.ended_arenas, views.ended_before.clone());
        if leaves {
            self.end_leaving_holder_borrows(views.first_borrow, span);
        } else {
            views.reached.push(left);
            views.ended_reached.extend(ended);
        }
        views.first_borrow = self.next_borrow_id;
    }

    /// Joins the paths: a binding may hold what any of them left in it, and an arena that one
    /// of them ended is ended.
    /// REQ-VIEW-0110, REQ-CLEAN-0068
    pub(in crate::semantic) fn join_held_views(&mut self, views: BranchViews) {
        self.ended_arenas = views.ended_reached;
        if !views.reached.is_empty() {
            self.binding_held_views = union(views.reached);
        }
    }

    /// Joins the path that evaluates the right operand of `&&` or `||` with the one that skips it.
    /// REQ-VIEW-0110
    pub(in crate::semantic) fn join_skipped_views(&mut self, views: BranchViews) {
        let acted = std::mem::take(&mut self.binding_held_views);
        self.binding_held_views = union([views.before, acted]);
    }
}

/// What each binding may hold when one of `paths` was taken.
pub(crate) fn union(paths: impl IntoIterator<Item = HeldViews>) -> HeldViews {
    let mut joined = HeldViews::new();
    for (binding, origin) in paths.into_iter().flatten() {
        let held = joined.remove(&binding).unwrap_or_default();
        joined.insert(binding, held.with(origin));
    }
    joined
}
