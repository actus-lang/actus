//! `actus lock` for registry dependencies (ADR-0139 rules R7 and R10): the
//! requirements of the manifests are resolved by the minimal version
//! selection of [`resolve`] and recorded as `[[registry_package]]` entries.

use std::path::{Path, PathBuf};

use super::model::{ActusLock, LockfileError};
use super::registry_entries::{LockedEdge, LockedRegistryPackage, REGISTRY_SOURCE_PREFIX};
use crate::configuration::dependencies::registry_requirements_with_effects;
use crate::packages::registry::{
    DEFAULT_REGISTRY_URL, IndexSource, ResolvedPackage, resolve_with_allowed_effects,
};

/// The lockfile of the manifest at `manifest`, with its registry dependencies
/// resolved against `source`. A manifest without registry dependencies gives
/// exactly the lockfile that `ActusLock::generate_from_manifest` gives.
///
/// REQ-PKG-0034
pub fn generate_resolved_lock(
    manifest: &Path,
    source: &dyn IndexSource,
) -> Result<ActusLock, LockfileError> {
    let mut lock = ActusLock::generate_path_lock(manifest)?;
    let (requirements, allowed) = registry_requirements_with_effects(manifest)
        .map_err(|error| LockfileError::on_manifest(error.to_string(), manifest))?;
    if requirements.is_empty() {
        return Ok(lock);
    }
    let graph = resolve_with_allowed_effects(&requirements, &allowed, source)
        .map_err(|error| LockfileError::on_manifest(error.to_string(), manifest))?;
    require_compiler_for_selected(&graph.packages)
        .map_err(|message| LockfileError::on_manifest(message, manifest))?;
    lock.packages.retain(|package| package.source.as_deref() != Some("registry"));
    let entries = graph.packages.iter().map(locked_entry).collect();
    Ok(lock.with_registry_packages(entries))
}

/// Every selected version must build with the running compiler: an index line
/// whose `compiler` is newer is an error that names the package, the version
/// and the compiler it needs. Selection never skips a version because of the
/// compiler, so the same manifests give the same lockfile with every compiler.
///
/// REQ-PKG-0068
fn require_compiler_for_selected(packages: &[ResolvedPackage]) -> Result<(), String> {
    let running = crate::packages::identity::Version::parse(env!("CARGO_PKG_VERSION"))
        .map_err(|error| error.to_string())?;
    match packages.iter().find(|package| package.entry.compiler > running) {
        Some(package) => Err(format!(
            "{} {} needs actus >= {}; this is actus {running}",
            package.identity.package(),
            package.entry.version,
            package.entry.compiler
        )),
        None => Ok(()),
    }
}

/// What writing a lockfile did: where it is, and the registry packages it
/// moved away from a version that was yanked.
///
/// REQ-PKG-0046
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LockReport {
    pub path: PathBuf,
    /// One sentence per package, `<owner>/<name> <old> was yanked; selected <new>`.
    pub moved_from_yanked: Vec<String>,
}

/// Writes the resolved lockfile next to `manifest` and returns its path. This
/// is the only place that writes registry entries into `Actus.lock`.
///
/// REQ-PKG-0034
pub fn sync_resolved_lock(
    manifest: &Path,
    source: &dyn IndexSource,
) -> Result<PathBuf, LockfileError> {
    sync_resolved_lock_with_report(manifest, source).map(|report| report.path)
}

/// Like [`sync_resolved_lock`], and compares the old lockfile with the new one:
/// a package whose old version was yanked and is not the selected one one
/// is reported, so that an explicit `actus lock` says why a version moved.
///
/// REQ-PKG-0034, REQ-PKG-0046
pub fn sync_resolved_lock_with_report(
    manifest: &Path,
    source: &dyn IndexSource,
) -> Result<LockReport, LockfileError> {
    let lock_path = manifest.with_file_name("Actus.lock");
    let old =
        std::fs::read_to_string(&lock_path).ok().and_then(|text| ActusLock::parse(&text).ok());
    let lock = generate_resolved_lock(manifest, source)?;
    let moved_from_yanked = old.map(|old| yanked_moves(&old, &lock, source)).unwrap_or_default();
    lock.write(&lock_path)?;
    Ok(LockReport { path: lock_path, moved_from_yanked })
}

fn yanked_moves(old: &ActusLock, new: &ActusLock, source: &dyn IndexSource) -> Vec<String> {
    let mut moves = Vec::new();
    for before in &old.registry_packages {
        let Some(after) =
            new.registry_packages.iter().find(|entry| entry.identity() == before.identity())
        else {
            continue;
        };
        if after.version == before.version {
            continue;
        }
        let Ok(package) = crate::packages::identity::PackageName::parse(&before.package) else {
            continue;
        };
        let Ok(entries) = source.versions(before.registry_url(), &package) else { continue };
        let was_yanked =
            entries.iter().any(|entry| entry.version.to_string() == before.version && entry.yanked);
        if was_yanked {
            moves.push(format!(
                "{} {} was yanked; selected {}",
                before.package, before.version, after.version
            ));
        }
    }
    moves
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
        effects: package.entry.effects.iter().map(|effect| effect.name().to_owned()).collect(),
    }
}
