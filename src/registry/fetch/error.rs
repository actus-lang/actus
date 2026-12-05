use std::fmt::{Display, Formatter};

/// What kind of failure a fetch is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FetchPackageErrorKind {
    /// The archive is not in the cache and `--offline` forbids downloading it.
    Offline,
    /// The registry could not be read or did not serve the archive.
    Download,
    /// The downloaded archive does not have the expected `sha256`.
    ChecksumMismatch,
    /// The archive holds an entry that is not a safe regular file.
    UnsafeArchive,
    /// A cache entry does not match the checksums recorded for it.
    CorruptCache,
    /// The cache could not be written.
    Cache,
}

/// A package that could not be fetched. The message names the package and the
/// version, and for a cache problem the entry to remove.
///
/// REQ-PKG-0025, REQ-PKG-0029, REQ-PKG-0030
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FetchPackageError {
    kind: FetchPackageErrorKind,
    message: String,
}

impl FetchPackageError {
    pub(super) fn new(kind: FetchPackageErrorKind, message: String) -> Self {
        Self { kind, message }
    }

    pub fn kind(&self) -> FetchPackageErrorKind {
        self.kind
    }
}

impl Display for FetchPackageError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for FetchPackageError {}
