//! The messages of a failed resolution. Each names the package and the path
//! from the root to every requirement it talks about, for example
//! `root -> work/a 1.0.0 -> work/pkg ^1.2`.

use std::collections::BTreeMap;

use super::error::{ResolveError, ResolveErrorKind};
use super::gather::{Origin, Request};
use super::graph::PackageIdentity;
use crate::packages::identity::Version;
use crate::packages::registry::{IndexEntry, IndexError};

/// What the messages need to know about the walk that found a requirement.
pub(super) struct Context<'a> {
    pub(super) first: &'a BTreeMap<PackageIdentity, Origin>,
    pub(super) selected: &'a BTreeMap<PackageIdentity, IndexEntry>,
}

impl Context<'_> {
    /// The path from the root to `request` on `identity`.
    ///
    /// REQ-PKG-0021
    pub(super) fn path(&self, identity: &PackageIdentity, request: &Request) -> String {
        let mut steps = Vec::new();
        self.prefix(&request.origin, &mut steps);
        steps.push(format!("{identity} {}", request.requirement));
        steps.join(" -> ")
    }

    fn prefix(&self, origin: &Origin, steps: &mut Vec<String>) {
        match origin {
            Origin::Root { via } => {
                steps.push("root".to_owned());
                steps.extend(via.iter().cloned());
            }
            Origin::Package { parent } => {
                if let Some(parent_origin) = self.first.get(parent) {
                    self.prefix(parent_origin, steps);
                }
                let version = self.selected.get(parent).map(|entry| entry.version.to_string());
                steps.push(format!("{parent} {}", version.unwrap_or_default()));
            }
        }
    }

    pub(super) fn index_failure(
        &self,
        identity: &PackageIdentity,
        request: &Request,
        error: &IndexError,
    ) -> ResolveError {
        ResolveError::new(
            ResolveErrorKind::Index,
            format!("{error}; needed by {}", self.path(identity, request)),
        )
    }

    pub(super) fn no_version(
        &self,
        identity: &PackageIdentity,
        request: &Request,
        entries: &[IndexEntry],
    ) -> ResolveError {
        let published = entries
            .iter()
            .map(|entry| {
                let yanked = if entry.yanked { " (yanked)" } else { "" };
                format!("{}{yanked}", entry.version)
            })
            .collect::<Vec<_>>();
        let listed = if published.is_empty() { "none".to_owned() } else { published.join(", ") };
        ResolveError::new(
            ResolveErrorKind::NoVersion,
            format!(
                "no published version of `{identity}` satisfies `{}`: {}; published versions: {listed}",
                request.requirement,
                self.path(identity, request)
            ),
        )
    }

    /// REQ-PKG-0021
    pub(super) fn conflict(
        &self,
        identity: &PackageIdentity,
        failing: &Request,
        raising: Option<&Request>,
        selected: &Version,
    ) -> ResolveError {
        let both = match raising {
            Some(raising) => {
                format!("`{}` and `{}`", self.path(identity, failing), self.path(identity, raising))
            }
            None => format!("`{}`", self.path(identity, failing)),
        };
        ResolveError::new(
            ResolveErrorKind::Conflict,
            format!(
                "one version of `{identity}` cannot satisfy every requirement: {both}; the selected version {selected} does not satisfy `{}`",
                failing.requirement
            ),
        )
    }
}
