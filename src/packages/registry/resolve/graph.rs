use std::fmt::{Display, Formatter};

use crate::packages::identity::PackageName;
use crate::packages::registry::DEFAULT_REGISTRY_URL;
use crate::packages::registry::IndexEntry;

/// A package of one registry: the base URL of the registry and the full name.
/// A graph holds one version of each identity.
///
/// REQ-PKG-0020
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct PackageIdentity {
    registry_url: String,
    package: PackageName,
}

impl PackageIdentity {
    /// The identity of `package` on the registry at `registry_url`; a trailing
    /// `/` of the URL does not make another registry.
    pub fn new(registry_url: &str, package: PackageName) -> Self {
        Self { registry_url: registry_url.trim_end_matches('/').to_owned(), package }
    }

    pub fn registry_url(&self) -> &str {
        &self.registry_url
    }

    pub fn package(&self) -> &PackageName {
        &self.package
    }
}

impl Display for PackageIdentity {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        if self.registry_url == DEFAULT_REGISTRY_URL {
            write!(formatter, "{}", self.package)
        } else {
            write!(formatter, "{} ({})", self.package, self.registry_url)
        }
    }
}

/// A dependency edge: the local name a package is imported under and the
/// package it names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedEdge {
    pub local_name: String,
    pub target: PackageIdentity,
}

/// A dependency of the root manifest or of a local package of it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RootEdge {
    /// The local names of the path packages between the root and the manifest
    /// that declares the dependency; empty for the root manifest.
    pub via: Vec<String>,
    pub edge: ResolvedEdge,
}

/// A package of the graph with its selected version.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedPackage {
    pub identity: PackageIdentity,
    /// The index line of the selected version.
    pub entry: IndexEntry,
    /// The dependencies of the selected version, by local name.
    pub dependencies: Vec<ResolvedEdge>,
}

/// The result of a resolution: sorted, and the same for the same manifests and
/// index content.
///
/// REQ-PKG-0020, REQ-PKG-0024
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ResolvedGraph {
    pub roots: Vec<RootEdge>,
    pub packages: Vec<ResolvedPackage>,
}

impl ResolvedGraph {
    /// The package of `identity`, when the graph holds it.
    pub fn package(&self, identity: &PackageIdentity) -> Option<&ResolvedPackage> {
        self.packages.iter().find(|package| &package.identity == identity)
    }
}

/// The identity a dependency of an index line points to: its own registry, or
/// the default registry.
pub(super) fn dependency_identity(
    registry: Option<&str>,
    package: &PackageName,
) -> PackageIdentity {
    PackageIdentity::new(registry.unwrap_or(DEFAULT_REGISTRY_URL), package.clone())
}
