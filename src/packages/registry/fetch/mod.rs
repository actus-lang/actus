//! Downloading registry archives into a cache and reading them back
//! (ADR-0139 rules R2 and R10).
//!
//! [`PackageFetcher::fetch`] returns the directory of an extracted package
//! that the lockfile names. A cached package is used without any transport
//! call after its checksums are checked again; a missing one is downloaded
//! through the transport of its registry, checked against the `sha256` before
//! anything is written, extracted by a reader that rejects every unsafe entry,
//! and published into the cache with one rename.

mod archive_reader;
mod cache_location;
mod entry_marker;
mod error;
mod package_fetcher;

pub use archive_reader::{ExtractLimits, extract_archive};
pub use cache_location::{
    actus_home_from_environment, cache_root_from_environment, default_actus_home,
    default_cache_root,
};
pub use error::{FetchPackageError, FetchPackageErrorKind};
pub use package_fetcher::{ArchiveRequest, PackageFetcher};
