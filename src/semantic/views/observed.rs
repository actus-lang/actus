//! The participants that a view observes, as a fact of the analysis (ADR-0046 2.3, ADR-0146).
//!
//! `origins` says what each expression observes. Here is what is known of it: the participants,
//! the part of each that the view lies in, and how two origins become one where paths meet.

use std::collections::BTreeSet;

use super::held::HeldViews;
use crate::lexer::SourceSpan;
use crate::semantic::loans::paths_overlap;

/// A participant that a view observes.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum OriginRoot {
    /// An `abs` parameter, by its binding: a participant that the caller keeps.
    Parameter(usize),
    /// A binding: an owner, a participant lent with `ins`, or an `abs` binding that keeps a value
    /// that nothing else holds.
    Binding(usize),
    /// What the participant that the caller handed over or lent holds: a view of a place that only
    /// the caller knows.
    Handed(usize),
    /// A value that nothing holds. It ends with the scope at this depth, the body of the verb or
    /// of the loop that the statement stands in.
    Temporary(usize),
    /// What the views observe that `binding` holds where a turn of the loop at `level` begins,
    /// which is known when the loop was analysed.
    Carried { level: usize, binding: usize },
}

/// The participants that a view, or every view of a value, observes. None for a literal.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Origin {
    roots: BTreeSet<OriginRoot>,
    /// The part of each binding among the roots that the view lies in, by its path of fields: the
    /// empty path for the whole binding, and for a view of which only the binding is known.
    parts: BTreeSet<(usize, String)>,
    /// Whether a view may be one of any place of a participant, and not only of one that its type
    /// tells.
    any_place: bool,
    /// The calls that give a view. One that gives a foreign view gives one of any place.
    calls: BTreeSet<SourceSpan>,
}

impl Origin {
    pub(in crate::semantic) fn of(root: OriginRoot) -> Self {
        Self::of_part(root, String::new())
    }

    /// A view that lies in the part of `root` at `path`.
    pub(super) fn of_part(root: OriginRoot, path: String) -> Self {
        let parts = match root {
            OriginRoot::Binding(index) => BTreeSet::from([(index, path)]),
            _ => BTreeSet::new(),
        };
        Self { roots: BTreeSet::from([root]), parts, ..Self::none() }
    }

    pub(in crate::semantic) fn none() -> Self {
        Self::default()
    }

    pub(super) fn roots(&self) -> impl Iterator<Item = OriginRoot> + '_ {
        self.roots.iter().copied()
    }

    pub(in crate::semantic) fn bindings(&self) -> Vec<usize> {
        self.roots()
            .filter_map(|root| match root {
                OriginRoot::Binding(index) => Some(index),
                _ => None,
            })
            .collect()
    }

    pub(in crate::semantic) fn with(mut self, other: Self) -> Self {
        self.roots.extend(other.roots);
        self.parts.extend(other.parts);
        self.any_place |= other.any_place;
        self.calls.extend(other.calls);
        self
    }

    /// The origin of what `call` gives, which is of any place of its participants when
    /// `any_place` holds.
    /// REQ-VIEW-0116
    pub(super) fn given_by(mut self, call: SourceSpan, any_place: bool) -> Self {
        self.any_place |= any_place;
        self.calls.insert(call);
        self
    }

    /// Whether a view may lie in the part of the binding `index` at `path`, or have it in the
    /// part that it lies in.
    /// REQ-VIEW-0107
    pub(in crate::semantic) fn views_part(&self, index: usize, path: &str) -> bool {
        self.parts.iter().any(|(owner, part)| *owner == index && paths_overlap(part, path))
    }

    pub(super) fn is_any_place(&self) -> bool {
        self.any_place
    }

    pub(in crate::semantic) fn calls(&self) -> &BTreeSet<SourceSpan> {
        &self.calls
    }

    /// What the origin says of `roots`.
    fn of_roots(&self, roots: BTreeSet<OriginRoot>) -> Self {
        let kept = |(index, _): &&(usize, String)| roots.contains(&OriginRoot::Binding(*index));
        let parts = self.parts.iter().filter(kept).cloned().collect();
        Self { roots, parts, any_place: self.any_place, calls: self.calls.clone() }
    }

    /// The origin without the participant `root`.
    pub(in crate::semantic) fn without(&self, root: OriginRoot) -> Self {
        self.of_roots(self.roots().filter(|other| *other != root).collect())
    }

    /// The part of the origin that is known when a loop was analysed.
    pub(in crate::semantic) fn carried(&self) -> Self {
        let carried = self.roots().filter(|root| matches!(root, OriginRoot::Carried { .. }));
        self.of_roots(carried.collect())
    }

    pub(in crate::semantic) fn is_none(&self) -> bool {
        self.roots.is_empty()
    }

    /// The origin, where `head` is what the bindings hold where a turn of the loop at `level`
    /// begins.
    /// REQ-VIEW-0110
    pub(in crate::semantic) fn in_every_turn(&self, level: usize, head: &HeldViews) -> Self {
        let (carried, own): (BTreeSet<_>, _) = self.roots().partition(
            |root| matches!(root, OriginRoot::Carried { level: found, .. } if *found == level),
        );
        carried.into_iter().fold(self.of_roots(own), |origin, root| match root {
            OriginRoot::Carried { binding, .. } => origin.with(head[&binding].clone()),
            _ => origin,
        })
    }

    /// The same participants, where `keeper` holds the values that nothing held.
    /// REQ-CLEAN-0082
    pub(super) fn kept_by(self, keeper: usize) -> Self {
        let (unheld, others): (BTreeSet<_>, _) =
            self.roots().partition(|root| matches!(root, OriginRoot::Temporary(_)));
        match unheld.is_empty() {
            true => self,
            false => self.of_roots(others).with(Self::of(OriginRoot::Binding(keeper))),
        }
    }
}

impl FromIterator<Origin> for Origin {
    fn from_iter<I: IntoIterator<Item = Origin>>(origins: I) -> Self {
        origins.into_iter().fold(Self::none(), Self::with)
    }
}
