//! `actus lock --upgrade` (ADR-0139 rule R8): the requirements of the manifest
//! are raised to the newest published versions, as a visible change of
//! `Actus.toml`, and then the lockfile is resolved as always.

use std::fs;
use std::path::Path;

use super::model::LockfileError;
use super::resolved::{LockReport, sync_resolved_lock_with_report};
use crate::configuration::manifest;
use crate::configuration::manifest::set_dependency_version;
use crate::configuration::manifest::{DependencySource, dependency_sources};
use crate::packages::identity::Version;
use crate::packages::registry::{IndexEntry, IndexSource};

/// What `--upgrade` did to one dependency.
///
/// REQ-PKG-0041
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpgradeChange {
    pub local_name: String,
    /// The requirement as the manifest wrote it.
    pub from: String,
    /// The requirement written instead, or `None` when the manifest keeps it.
    pub to: Option<String>,
    /// Why the requirement is kept, when it is: an exact requirement, a range,
    /// a pre-release, or already the newest.
    pub reason: Option<&'static str>,
}

/// What `actus lock --upgrade` did: the changes to the manifest and the
/// lockfile that was written.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpgradeReport {
    pub changes: Vec<UpgradeChange>,
    pub lock: LockReport,
}

/// Raises the requirements of the registry dependencies of the manifest at
/// `manifest` (all of them, or the one named `only`) to the newest published
/// version that is not yanked and has the major of the requirement, writes
/// `Actus.toml` with only those values changed, and writes the lockfile. When
/// the lockfile cannot be resolved, the manifest is written back as it was.
///
/// REQ-PKG-0041
pub fn upgrade_and_lock(
    manifest: &Path,
    only: Option<&str>,
    source: &dyn IndexSource,
) -> Result<UpgradeReport, LockfileError> {
    let original = fs::read_to_string(manifest).map_err(|error| {
        LockfileError::on_manifest(format!("cannot read the manifest: {error}"), manifest)
    })?;
    let (text, changes) = upgraded_text(manifest, &original, only, source)?;
    if text != original {
        fs::write(manifest, &text).map_err(|error| {
            LockfileError::on_manifest(format!("cannot write the manifest: {error}"), manifest)
        })?;
    }
    match sync_resolved_lock_with_report(manifest, source) {
        Ok(lock) => Ok(UpgradeReport { changes, lock }),
        Err(error) => {
            let _ = fs::write(manifest, original);
            Err(error)
        }
    }
}

fn upgraded_text(
    manifest_path: &Path,
    original: &str,
    only: Option<&str>,
    source: &dyn IndexSource,
) -> Result<(String, Vec<UpgradeChange>), LockfileError> {
    let on_manifest = |message: String| LockfileError::on_manifest(message, manifest_path);
    let parsed = manifest::read(manifest_path).map_err(|error| on_manifest(error.to_string()))?;
    let sources = dependency_sources(&parsed).map_err(|error| on_manifest(error.to_string()))?;
    if let Some(name) = only
        && !matches!(sources.get(name), Some(DependencySource::Registry(_)))
    {
        return Err(on_manifest(format!("`{name}` is not a registry dependency of the manifest")));
    }
    let mut text = original.to_owned();
    let mut changes = Vec::new();
    for (local_name, dependency) in &sources {
        let DependencySource::Registry(dependency) = dependency else { continue };
        if only.is_some_and(|name| name != local_name) {
            continue;
        }
        let entries = source
            .versions(&dependency.registry_url, &dependency.package)
            .map_err(|error| on_manifest(error.to_string()))?;
        let change = upgraded_requirement(local_name, &dependency.requirement_text, &entries);
        if let Some(to) = &change.to {
            text = set_dependency_version(&text, local_name, to)
                .map_err(|error| on_manifest(error.to_string()))?;
        }
        changes.push(change);
    }
    Ok((text, changes))
}

/// The change of one requirement given the published `entries`.
fn upgraded_requirement(local_name: &str, written: &str, entries: &[IndexEntry]) -> UpgradeChange {
    let kept = |reason| UpgradeChange {
        local_name: local_name.to_owned(),
        from: written.to_owned(),
        to: None,
        reason: Some(reason),
    };
    let requirement = written.trim();
    if requirement.contains(',') || requirement.starts_with(['>', '<']) {
        return kept("a range is left as it is");
    }
    if requirement.starts_with('=') {
        return kept("an exact requirement is left as it is");
    }
    let (operator, number) = match requirement.chars().next() {
        Some(first @ ('^' | '~')) => (first.to_string(), &requirement[1..]),
        _ => (String::new(), requirement),
    };
    let Some(minimum) = partial_version(number) else {
        return kept("a requirement that names a pre-release is left as it is");
    };
    let newest = entries
        .iter()
        .filter(|entry| !entry.yanked && !entry.version.is_pre_release())
        .filter(|entry| same_compatibility(&entry.version, &minimum))
        .map(|entry| &entry.version)
        .max();
    match newest {
        Some(newest) if *newest > minimum => UpgradeChange {
            local_name: local_name.to_owned(),
            from: written.to_owned(),
            to: Some(format!("{operator}{newest}")),
            reason: None,
        },
        _ => kept("it already allows the newest compatible version"),
    }
}

/// `1`, `1.2` or `1.2.3` as the version with the missing numbers zero; `None`
/// for anything else, such as a pre-release.
fn partial_version(text: &str) -> Option<Version> {
    let mut numbers = text.trim().split('.');
    let mut next = || numbers.next().map_or(Some(0), |part| part.parse::<u64>().ok());
    let version = Version::new(next()?, next()?, next()?);
    numbers.next().is_none().then_some(version)
}

/// Whether `candidate` is compatible with `base` in the sense of `^`: the same
/// major version, or for major 0 the same minor version.
fn same_compatibility(candidate: &Version, base: &Version) -> bool {
    candidate.major == base.major && (base.major != 0 || candidate.minor == base.minor)
}
