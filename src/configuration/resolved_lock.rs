//! `actus lock` for registry dependencies (ADR-0139 rules R7 and R10): the
//! requirements of the manifests are resolved by the minimal version
//! selection of [`resolve`] and recorded as `[[registry_package]]` entries.

use std::path::{Path, PathBuf};

use super::lockfile::{ActusLock, LockfileError};
use super::lockfile_registry::{LockedEdge, LockedRegistryPackage, REGISTRY_SOURCE_PREFIX};
use super::registry_requirements::registry_requirements;
use crate::registry::{DEFAULT_REGISTRY_URL, IndexSource, ResolvedPackage, resolve};

/// The lockfile of the manifest at `manifest`, with its registry dependencies
/// resolved against `source`. A manifest without registry dependencies gives
/// exactly the lockfile that `ActusLock::generate_from_manifest` gives.
///
/// REQ-PKG-0034
pub fn generate_resolved_lock(
    manifest: &Path,
    source: &dyn IndexSource,
) -> Result<ActusLock, LockfileError> {
    let mut lock = ActusLock::generate_from_manifest(manifest)?;
    let requirements = registry_requirements(manifest)
        .map_err(|error| LockfileError::on_manifest(error.to_string(), manifest))?;
    if requirements.is_empty() {
        return Ok(lock);
    }
    let graph = resolve(&requirements, source)
        .map_err(|error| LockfileError::on_manifest(error.to_string(), manifest))?;
    lock.packages.retain(|package| package.source.as_deref() != Some("registry"));
    let entries = graph.packages.iter().map(locked_entry).collect();
    Ok(lock.with_registry_packages(entries))
}

/// Writes the resolved lockfile next to `manifest` and returns its path. This
/// is the only place that writes registry entries into `Actus.lock`.
///
/// REQ-PKG-0034
pub fn sync_resolved_lock(
    manifest: &Path,
    source: &dyn IndexSource,
) -> Result<PathBuf, LockfileError> {
    let lock_path = manifest.with_file_name("Actus.lock");
    generate_resolved_lock(manifest, source)?.write(&lock_path)?;
    Ok(lock_path)
}

fn locked_entry(package: &ResolvedPackage) -> LockedRegistryPackage {
    let mut dependencies = package
        .entry
        .dependencies
        .iter()
        .map(|dependency| LockedEdge {
            name: dependency.local_name.clone(),
            package: dependency.package.to_string(),
            registry: dependency
                .registry
                .as_deref()
                .map(|url| url.trim_end_matches('/'))
                .filter(|url| *url != DEFAULT_REGISTRY_URL)
                .map(str::to_owned),
            requirement: dependency.requirement.to_string(),
        })
        .collect::<Vec<_>>();
    dependencies.sort_by(|left, right| left.name.cmp(&right.name));
    LockedRegistryPackage {
        package: package.identity.package().to_string(),
        version: package.entry.version.to_string(),
        source: format!("{REGISTRY_SOURCE_PREFIX}{}", package.identity.registry_url()),
        checksum: package.entry.checksum.clone(),
        dependencies,
    }
}
