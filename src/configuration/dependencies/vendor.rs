//! `actus vendor` (ADR-0139 rule R10): the archives the lockfile names are
//! copied into the project, so a build needs no registry.

use std::fs;
use std::path::{Path, PathBuf};

use super::registry_packages::vendored_archive;
use crate::configuration::lockfile::{ActusLock, LockfileError};
use crate::configuration::manifest::set_vendor_directory;
use crate::packages::identity::{PackageName, Version};
use crate::packages::integrity::sha256_checksum;
use crate::packages::registry::{ArchiveRequest, PackageFetcher, RegistryContext, RegistryReader};

/// What `actus vendor` did.
///
/// REQ-PKG-0043
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VendorReport {
    pub directory: PathBuf,
    /// The archives written.
    pub copied: usize,
    /// The archives that were already there, with the checksum of the lockfile.
    pub kept: usize,
}

/// Copies the archive of every registry package of `Actus.lock` into
/// `<directory>/<owner>/<name>/<version>.tar`, each compared with the checksum
/// of the lockfile before it is written, and records `directory` as the
/// manifest's `[vendor]` directory. An archive that is already there with the
/// right checksum is kept. The lockfile must match the manifest; with
/// `--offline` an archive that is missing is an error.
///
/// REQ-PKG-0043, REQ-PKG-0044
pub fn vendor_archives(
    manifest: &Path,
    directory: &str,
    context: &RegistryContext,
) -> Result<VendorReport, LockfileError> {
    let on_manifest = |message: String| LockfileError::on_manifest(message, manifest);
    let lock_path = manifest.with_file_name("Actus.lock");
    let source = fs::read_to_string(&lock_path).map_err(|error| {
        LockfileError::new(format!("cannot read `{}`: {error}", lock_path.display()))
    })?;
    let lock = ActusLock::parse(&source)?;
    lock.validate_against_manifest(manifest)?;
    let original = fs::read_to_string(manifest)
        .map_err(|error| on_manifest(format!("cannot read the manifest: {error}")))?;
    let text = set_vendor_directory(&original, directory)
        .map_err(|error| on_manifest(error.to_string()))?;
    let vendor = manifest.parent().unwrap_or_else(|| Path::new(".")).join(directory);
    let fetcher = PackageFetcher::new(
        context.cache_root().unwrap_or_else(|| Path::new("")),
        context.offline(),
    );
    let (mut copied, mut kept) = (0, 0);
    for entry in &lock.registry_packages {
        let package = PackageName::parse(&entry.package).map_err(&on_manifest)?;
        let version =
            Version::parse(&entry.version).map_err(|error| on_manifest(error.to_string()))?;
        let target = vendored_archive(&vendor, &entry.package, &version);
        if fs::read(&target).is_ok_and(|bytes| sha256_checksum(&bytes) == entry.checksum) {
            kept += 1;
            continue;
        }
        let request = ArchiveRequest {
            registry_url: entry.registry_url(),
            package: &package,
            version: &version,
            checksum: &entry.checksum,
        };
        let reader = RegistryReader::open(entry.registry_url())
            .map_err(|error| on_manifest(error.to_string()))?;
        let bytes = fetcher
            .download_archive(&request, &reader)
            .map_err(|error| on_manifest(error.to_string()))?;
        write_archive(&target, &bytes).map_err(&on_manifest)?;
        copied += 1;
    }
    if text != original {
        fs::write(manifest, text)
            .map_err(|error| on_manifest(format!("cannot write the manifest: {error}")))?;
    }
    Ok(VendorReport { directory: vendor, copied, kept })
}

/// Writes `bytes` to `target` through a temporary file next to it.
fn write_archive(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = target.parent().ok_or_else(|| "no directory for the archive".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create `{}`: {error}", parent.display()))?;
    let temporary = parent.join(format!(".vendor-{}.tmp", std::process::id()));
    fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, target)).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("cannot write `{}`: {error}", target.display())
    })
}
