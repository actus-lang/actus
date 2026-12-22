//! `actus lock --check` (ADR-0139 rules R2 and R10): the lockfile is compared
//! with the manifests, and with the cache where the cache has the archives.
//! Nothing is resolved and no registry is read.

use std::fs;
use std::path::Path;

use super::lockfile::{ActusLock, LockfileError};
use crate::packages::identity::{PackageName, Version};
use crate::packages::registry::{ArchiveRequest, PackageFetcher, RegistryContext};

/// Checks `Actus.lock` next to `manifest`: it must match the manifests
/// (REQ-PKG-0037), and the cache entry of each of its registry packages that
/// exists must have been made from the archive the lockfile names and its
/// files must still have the content checksum recorded when they were
/// written, as a build requires before it uses the entry. A later
/// publish or yank of a version cannot make this fail, because no registry is
/// read.
///
/// REQ-PKG-0039, REQ-PKG-0040
pub fn check_lockfile(manifest: &Path, context: &RegistryContext) -> Result<(), LockfileError> {
    let lock_path = manifest.with_file_name("Actus.lock");
    let source = fs::read_to_string(&lock_path).map_err(|error| {
        LockfileError::new(format!("cannot read `{}`: {error}", lock_path.display()))
    })?;
    let lock = ActusLock::parse(&source)?;
    lock.validate_against_manifest(manifest)?;
    let Some(cache_root) = context.cache_root() else { return Ok(()) };
    let fetcher = PackageFetcher::new(cache_root, true);
    for entry in &lock.registry_packages {
        let package = PackageName::parse(&entry.package).map_err(LockfileError::new)?;
        let version = Version::parse(&entry.version)
            .map_err(|error| LockfileError::new(error.to_string()))?;
        let request = ArchiveRequest {
            registry_url: entry.registry_url(),
            package: &package,
            version: &version,
            checksum: &entry.checksum,
        };
        let cached = fetcher
            .cached_archive_checksum(&request)
            .map_err(|error| LockfileError::new(error.to_string()))?;
        if let Some(cached) = cached.filter(|cached| *cached != entry.checksum) {
            return Err(LockfileError::new(format!(
                "Actus.lock is out of date: the cached archive of `{} {}` has the checksum `{cached}`, but the lockfile names `{}`; remove the cache entry or run `actus lock` to update it",
                entry.package, entry.version, entry.checksum
            )));
        }
        fetcher
            .verify_cached_entry(&request)
            .map_err(|error| LockfileError::new(error.to_string()))?;
    }
    Ok(())
}
