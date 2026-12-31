//! What the bindings of a verb hold of views, on the path that is analysed
//! (ADR-0046 2.3).
//!
//! The participants that the views in a binding observe are a fact of the
//! path: an assignment of the whole binding replaces them, and where paths
//! meet, after the branches of an `if`, the arms of a `case` or the right
//! operand of `&&`, the binding may hold what any of them left in it. Loops
//! are joined in `analyzer::loop_views`.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use super::observed::Origin;
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;

use crate::semantic::ownership::ArenaBranches;

/// What each binding holds of views on one path.
pub(crate) type HeldViews = BTreeMap<usize, Origin>;

/// What the bindings hold on the paths that a branch takes, and the arenas that they have.
pub(in crate::semantic) struct BranchViews {
    before: HeldViews,
    reached: Vec<HeldViews>,
    arenas: ArenaBranches,
    /// The first borrow that the current path can have made.
    first_borrow: usize,
}

impl Analyzer {
    /// Starts the first of several paths.
    pub(in crate::semantic) fn fork_held_views(&self) -> BranchViews {
        BranchViews {
            before: self.binding_held_views.clone(),
            reached: Vec::new(),
            arenas: self.fork_arenas(),
            first_borrow: self.next_borrow_id,
        }
    }

    /// Ends the path of the branch at `span`, which takes part in the join unless it `leaves`
    /// the verb or the loop, and starts the next one. The value of the path brings the arenas
    /// `given`.
    pub(in crate::semantic) fn end_held_views(
        &mut self,
        views: &mut BranchViews,
        leaves: bool,
        given: &BTreeSet<usize>,
        span: SourceSpan,
    ) {
        let left = std::mem::replace(&mut self.binding_held_views, views.before.clone());
        self.end_arena_path(&mut views.arenas, leaves, given);
        if leaves {
            self.end_leaving_holder_borrows(views.first_borrow, span);
        } else {
            views.reached.push(left);
        }
        views.first_borrow = self.next_borrow_id;
    }

    /// Joins the paths: a binding may hold what any of them left in it. The arenas of the paths
    /// are joined after the states of their owners (`join_arenas`).
    /// REQ-VIEW-0110
    pub(in crate::semantic) fn join_held_views(&mut self, views: BranchViews) -> ArenaBranches {
        if !views.reached.is_empty() {
            self.binding_held_views = union(views.reached);
        }
        views.arenas
    }

    /// Joins the path that evaluates the right operand of `&&` or `||` with the one that skips it.
    /// REQ-VIEW-0110
    pub(in crate::semantic) fn join_skipped_views(&mut self, views: BranchViews) {
        let acted = std::mem::take(&mut self.binding_held_views);
        self.binding_held_views = union([views.before, acted]);
        self.join_skipped_arenas(views.arenas);
    }
}

/// What each binding may hold when one of `paths` was taken.
pub(crate) fn union(paths: impl IntoIterator<Item = HeldViews>) -> HeldViews {
    let mut paths = paths.into_iter();
    let mut joined = paths.next().unwrap_or_default();
    for (binding, origin) in paths.flatten() {
        match joined.entry(binding) {
            Entry::Vacant(held) => {
                held.insert(origin);
            }
            // A path leaves most of the bindings as they were.
            Entry::Occupied(held) if *held.get() == origin => {}
            Entry::Occupied(mut held) => {
                let before = std::mem::take(held.get_mut());
                held.insert(before.with(origin));
            }
        }
    }
    joined
}
