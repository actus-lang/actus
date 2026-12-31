//! The registry packages of `Actus.lock` (ADR-0009, ADR-0139 rule R10).
//!
//! Every registry package of the build is one `[[registry_package]]` entry:
//! the full name, the selected version, the registry it comes from, the
//! checksum of its archive and its own dependency edges, so the graph can be
//! audited from the lockfile alone. Local `path` packages stay in
//! `[[package]]`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::model::LockfileError;
use crate::configuration::manifest::DEFAULT_REGISTRY_URL;
use crate::packages::identity::Version;
use crate::packages::identity::VersionConstraint;
use crate::packages::identity::{PackageName, is_module_name};
use crate::packages::integrity::is_sha256_checksum;

/// The prefix of the `source` of a registry package: `registry+<base URL>`.
pub const REGISTRY_SOURCE_PREFIX: &str = "registry+";

/// One registry package of the build.
///
/// REQ-PKG-0033
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockedRegistryPackage {
    /// The full name `<owner>/<name>`.
    pub package: String,
    pub version: String,
    /// `registry+<base URL>`.
    pub source: String,
    /// The `sha256` of the archive, `sha256:<64 hex digits>`.
    pub checksum: String,
    /// The packages this one imports, by the local name it imports them under.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<LockedEdge>,
    /// The effect set the index line claims for the version, sorted; absent
    /// when it claims none. A build compares it with what the package
    /// performs (REQ-EFF-0003).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<String>,
}

/// A dependency edge of a registry package: the local name it is imported under,
/// the package it names and the requirement that was resolved.
///
/// REQ-PKG-0033
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockedEdge {
    pub name: String,
    pub package: String,
    /// The base URL of the registry of the package; absent for the default
    /// registry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
    pub requirement: String,
}

/// A package of a registry: its base URL, without a trailing `/`, and its
/// full name.
pub(super) type Identity = (String, String);

impl LockedRegistryPackage {
    /// The base URL of the registry this package comes from.
    pub fn registry_url(&self) -> &str {
        self.source.strip_prefix(REGISTRY_SOURCE_PREFIX).unwrap_or(&self.source)
    }

    pub(super) fn identity(&self) -> Identity {
        (normalize(self.registry_url()), self.package.clone())
    }

    fn sort_key(&self) -> (&str, &str, &str) {
        (&self.source, &self.package, &self.version)
    }
}

impl LockedEdge {
    /// The package this edge points at: its registry base URL and full name.
    pub(in crate::configuration) fn target_identity(&self) -> Identity {
        self.target()
    }

    pub(super) fn target(&self) -> Identity {
        (normalize(self.registry.as_deref().unwrap_or(DEFAULT_REGISTRY_URL)), self.package.clone())
    }
}

pub(in crate::configuration) fn normalize(url: &str) -> String {
    url.trim_end_matches('/').to_owned()
}

pub(super) fn out_of_date(problem: String) -> LockfileError {
    LockfileError::new(format!(
        "Actus.lock is out of date: {problem}; run `actus lock` to update it"
    ))
}

/// Checks the registry packages of a lockfile on their own: forms, order, one
/// version of each package, and edges that point at entries of the lockfile.
///
/// REQ-PKG-0033
pub(super) fn validate_registry_packages(
    packages: &[LockedRegistryPackage],
) -> Result<(), LockfileError> {
    for package in packages {
        validate_entry(package)?;
    }
    if packages.windows(2).any(|pair| pair[0].sort_key() > pair[1].sort_key()) {
        return Err(LockfileError::new(
            "Actus.lock registry packages must be sorted deterministically",
        ));
    }
    let mut identities = BTreeSet::new();
    for package in packages {
        if !identities.insert(package.identity()) {
            return Err(out_of_date(format!(
                "`{}` is locked at more than one version, and a build holds one version of a package",
                package.package
            )));
        }
    }
    for package in packages {
        for edge in &package.dependencies {
            if !identities.contains(&edge.target()) {
                return Err(out_of_date(format!(
                    "`{} {}` depends on `{}`, which is not locked",
                    package.package, package.version, edge.package
                )));
            }
        }
    }
    Ok(())
}

fn validate_entry(package: &LockedRegistryPackage) -> Result<(), LockfileError> {
    let name = format!("{} {}", package.package, package.version);
    PackageName::parse(&package.package).map_err(out_of_date)?;
    Version::parse(&package.version)
        .map_err(|error| out_of_date(format!("`{name}` has an invalid version: {error}")))?;
    let url = package.source.strip_prefix(REGISTRY_SOURCE_PREFIX).unwrap_or("");
    if !(url.starts_with("https://") || url.starts_with("file://")) {
        return Err(out_of_date(format!(
            "the source `{}` of `{name}` is not `registry+<https:// or file:// base URL>`",
            package.source
        )));
    }
    if !is_sha256_checksum(&package.checksum) {
        return Err(out_of_date(format!(
            "the checksum `{}` of `{name}` is not of the form `sha256:<64 hex digits>`",
            package.checksum
        )));
    }
    for edge in &package.dependencies {
        validate_edge(&name, edge)?;
    }
    Ok(())
}

fn validate_edge(owner: &str, edge: &LockedEdge) -> Result<(), LockfileError> {
    if !is_module_name(&edge.name) {
        return Err(out_of_date(format!(
            "`{owner}` has the dependency name `{}`, which is not a module name",
            edge.name
        )));
    }
    PackageName::parse(&edge.package)
        .map_err(|problem| out_of_date(format!("a dependency of `{owner}`: {problem}")))?;
    VersionConstraint::parse(&edge.requirement).map_err(|error| {
        out_of_date(format!("`{owner}` has an invalid requirement `{}`: {error}", edge.requirement))
    })?;
    if let Some(registry) = &edge.registry
        && !(registry.starts_with("https://") || registry.starts_with("file://"))
    {
        return Err(out_of_date(format!(
            "a dependency of `{owner}` names the registry `{registry}`, which is not an `https://` or `file://` base URL"
        )));
    }
    Ok(())
}
