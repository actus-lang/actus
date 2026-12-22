use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::archive_reader::{ExtractLimits, extract_archive};
use super::cache_location::entry_directory;
use super::entry_marker::{EntryMarker, PACKAGE_DIRECTORY, content_checksum};
use super::error::{FetchPackageError, FetchPackageErrorKind as Kind};
use crate::packages::identity::{PackageName, Version};
use crate::packages::integrity::sha256_checksum;
use crate::packages::registry::RegistryReader;

/// The archive of one package version, as the lockfile names it.
///
/// REQ-PKG-0025
#[derive(Clone, Debug)]
pub struct ArchiveRequest<'a> {
    /// The base URL of the registry.
    pub registry_url: &'a str,
    pub package: &'a PackageName,
    pub version: &'a Version,
    /// The `sha256` the archive must have, `sha256:<64 hex digits>`.
    pub checksum: &'a str,
}

impl ArchiveRequest<'_> {
    fn label(&self) -> String {
        format!("{} {}", self.package, self.version)
    }
}

/// Fetches package archives into a cache under `cache_root`.
///
/// REQ-PKG-0025
#[derive(Clone, Debug)]
pub struct PackageFetcher {
    cache_root: PathBuf,
    offline: bool,
    limits: ExtractLimits,
}

impl PackageFetcher {
    /// A fetcher that caches under `cache_root`. With `offline` set it never
    /// calls a transport: a package that is not in the cache is an error.
    pub fn new(cache_root: impl Into<PathBuf>, offline: bool) -> Self {
        Self { cache_root: cache_root.into(), offline, limits: ExtractLimits::default() }
    }

    /// The same fetcher with other extraction limits.
    pub fn with_limits(mut self, limits: ExtractLimits) -> Self {
        self.limits = limits;
        self
    }

    /// The cache directory of the package, which holds `package/` and the
    /// marker. It exists only after a successful fetch.
    ///
    /// REQ-PKG-0026
    pub fn entry_directory(&self, request: &ArchiveRequest<'_>) -> PathBuf {
        entry_directory(&self.cache_root, request.registry_url, request.package, request.version)
    }

    /// Returns the directory of the extracted package.
    ///
    /// A cached entry is used, after its checksums are checked again, with no
    /// call to `reader`. Otherwise, unless `--offline`, the archive is
    /// downloaded through `reader` from the `dl` template of its registry,
    /// compared with the expected `sha256` before anything is written,
    /// extracted into a temporary directory next to the entry, and renamed
    /// into place.
    ///
    /// REQ-PKG-0025, REQ-PKG-0027, REQ-PKG-0029, REQ-PKG-0030, REQ-PKG-0032
    pub fn fetch(
        &self,
        request: &ArchiveRequest<'_>,
        reader: &RegistryReader,
    ) -> Result<PathBuf, FetchPackageError> {
        let entry = self.entry_directory(request);
        if entry.exists() {
            return verify_entry(request, &entry);
        }
        if self.offline {
            return Err(FetchPackageError::new(
                Kind::Offline,
                format!(
                    "{} is not in the cache (`{}`) and --offline does not allow downloading it",
                    request.label(),
                    entry.display()
                ),
            ));
        }
        let archive = self.download(request, reader)?;
        self.publish(request, &entry, &archive)
    }

    /// The bytes of the archive of `request`, downloaded through `reader` and
    /// compared with the expected `sha256`. Nothing is cached.
    ///
    /// REQ-PKG-0025, REQ-PKG-0030
    pub fn download_archive(
        &self,
        request: &ArchiveRequest<'_>,
        reader: &RegistryReader,
    ) -> Result<Vec<u8>, FetchPackageError> {
        if self.offline {
            return Err(FetchPackageError::new(
                Kind::Offline,
                format!("{} must be downloaded, and --offline does not allow it", request.label()),
            ));
        }
        self.download(request, reader)
    }

    /// Returns the directory of the package of `request` from the archive at
    /// `archive`, a vendored copy, with no call to any registry: a cached entry
    /// is verified and used, otherwise the file is compared with the expected
    /// `sha256` and extracted as a downloaded archive is.
    ///
    /// REQ-PKG-0044
    pub fn fetch_vendored(
        &self,
        request: &ArchiveRequest<'_>,
        archive: &Path,
    ) -> Result<PathBuf, FetchPackageError> {
        let entry = self.entry_directory(request);
        if entry.exists() {
            return verify_entry(request, &entry);
        }
        let bytes = fs::read(archive).map_err(|error| {
            FetchPackageError::new(
                Kind::Download,
                format!(
                    "the vendored archive of {} cannot be read at `{}`: {error}; run `actus vendor`",
                    request.label(),
                    archive.display()
                ),
            )
        })?;
        let actual = sha256_checksum(&bytes);
        if actual != request.checksum {
            return Err(FetchPackageError::new(
                Kind::ChecksumMismatch,
                format!(
                    "the vendored archive of {} at `{}` has the checksum `{actual}`, expected `{}`; nothing was cached",
                    request.label(),
                    archive.display(),
                    request.checksum
                ),
            ));
        }
        self.publish(request, &entry, &bytes)
    }

    /// The `sha256` of the archive a cache entry of `request` was made from,
    /// or `None` when the package is not in the cache. The files are not
    /// read again.
    ///
    /// REQ-PKG-0040
    pub fn cached_archive_checksum(
        &self,
        request: &ArchiveRequest<'_>,
    ) -> Result<Option<String>, FetchPackageError> {
        let entry = self.entry_directory(request);
        if !entry.exists() {
            return Ok(None);
        }
        EntryMarker::read(&entry).map(|marker| Some(marker.archive)).map_err(|problem| {
            FetchPackageError::new(
                Kind::CorruptCache,
                format!(
                    "the cache entry of {} is not valid: {problem}; remove the directory `{}` and run the command again",
                    request.label(),
                    entry.display()
                ),
            )
        })
    }

    /// Checks the cache entry of `request` the way a build does before it uses
    /// it: the marker names the archive of the request and the extracted files
    /// still have the content checksum recorded when they were written. A
    /// package that is not in the cache passes. Nothing is repaired.
    ///
    /// REQ-PKG-0040
    pub fn verify_cached_entry(
        &self,
        request: &ArchiveRequest<'_>,
    ) -> Result<(), FetchPackageError> {
        let entry = self.entry_directory(request);
        if !entry.exists() {
            return Ok(());
        }
        verify_entry(request, &entry).map(|_| ())
    }

    fn download(
        &self,
        request: &ArchiveRequest<'_>,
        reader: &RegistryReader,
    ) -> Result<Vec<u8>, FetchPackageError> {
        let download = |error: crate::packages::registry::IndexError| {
            FetchPackageError::new(
                Kind::Download,
                format!("cannot download {}: {error}", request.label()),
            )
        };
        let config = reader.config().map_err(download)?;
        let url = config.archive_url(request.package, request.version);
        let bytes = reader.download(&url).map_err(download)?;
        let actual = sha256_checksum(&bytes);
        if actual != request.checksum {
            return Err(FetchPackageError::new(
                Kind::ChecksumMismatch,
                format!(
                    "the archive of {} at {url} has the checksum `{actual}`, expected `{}`; nothing was cached",
                    request.label(),
                    request.checksum
                ),
            ));
        }
        Ok(bytes)
    }

    /// Extracts the verified archive next to `entry` and renames it into
    /// place; when another writer got there first, the entry that is there is
    /// verified and used.
    ///
    /// REQ-PKG-0027
    fn publish(
        &self,
        request: &ArchiveRequest<'_>,
        entry: &Path,
        archive: &[u8],
    ) -> Result<PathBuf, FetchPackageError> {
        let cache_error = |problem: String| {
            FetchPackageError::new(
                Kind::Cache,
                format!("cannot cache {}: {problem}", request.label()),
            )
        };
        let parent = entry.parent().ok_or_else(|| cache_error("no cache directory".to_owned()))?;
        fs::create_dir_all(parent).map_err(|error| {
            cache_error(format!("cannot create `{}`: {error}", parent.display()))
        })?;
        let temporary = TemporaryDirectory::next_to(parent);
        let package = temporary.path.join(PACKAGE_DIRECTORY);
        fs::create_dir_all(&package).map_err(|error| cache_error(error.to_string()))?;
        extract_archive(archive, &package, &self.limits).map_err(|problem| {
            FetchPackageError::new(
                Kind::UnsafeArchive,
                format!("the archive of {} is not safe to extract: {problem}", request.label()),
            )
        })?;
        let content = content_checksum(&package).map_err(cache_error)?;
        EntryMarker { archive: request.checksum.to_owned(), content }
            .write(&temporary.path)
            .map_err(cache_error)?;
        match fs::rename(&temporary.path, entry) {
            Ok(()) => Ok(entry.join(PACKAGE_DIRECTORY)),
            Err(_) if entry.exists() => verify_entry(request, entry),
            Err(error) => {
                Err(cache_error(format!("cannot move it into `{}`: {error}", entry.display())))
            }
        }
    }
}

/// Checks a cache entry before it is used: its marker names the expected
/// archive checksum, and the extracted files still have the content checksum
/// recorded when they were written. Nothing is repaired or removed.
///
/// REQ-PKG-0029
fn verify_entry(request: &ArchiveRequest<'_>, entry: &Path) -> Result<PathBuf, FetchPackageError> {
    let corrupt = |problem: String| {
        FetchPackageError::new(
            Kind::CorruptCache,
            format!(
                "the cache entry of {} is not valid: {problem}; remove the directory `{}` and run the command again",
                request.label(),
                entry.display()
            ),
        )
    };
    let marker = EntryMarker::read(entry).map_err(corrupt)?;
    if marker.archive != request.checksum {
        return Err(corrupt(format!(
            "it holds the archive `{}`, but `{}` is expected",
            marker.archive, request.checksum
        )));
    }
    let package = entry.join(PACKAGE_DIRECTORY);
    let content = content_checksum(&package).map_err(corrupt)?;
    if content != marker.content {
        return Err(corrupt(format!(
            "its files have the checksum `{content}`, but `{}` was recorded",
            marker.content
        )));
    }
    Ok(package)
}

/// A directory next to the cache entry that is removed when dropped, whether or
/// not the entry was published (after a rename nothing is left to remove).
struct TemporaryDirectory {
    path: PathBuf,
}

impl TemporaryDirectory {
    fn next_to(parent: &Path) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name =
            format!(".fetch-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        Self { path: parent.join(name) }
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
