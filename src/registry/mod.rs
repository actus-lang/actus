mod cache;
mod context;
mod default_registry;
mod fetch;
mod index;
mod local;
mod remote;
mod resolve;
mod trust;

pub use cache::PackageCache;
pub use context::RegistryContext;
pub use default_registry::DEFAULT_REGISTRY_URL;
pub use fetch::{
    ArchiveRequest, ExtractLimits, FetchPackageError, FetchPackageErrorKind, PackageFetcher,
    cache_root_from_environment, default_cache_root, extract_archive,
};
pub use index::{PackageIndex, PackageRecord};
pub use local::{LocalRegistry, RegistryError};
pub use remote::{
    FetchError, FileTransport, HttpsTransport, IndexDependency, IndexEntry, IndexError,
    RegistryConfig, RegistryReader, RegistryTransport,
};
pub use resolve::{
    AllowedEffects, IndexSource, OfflineIndexSource, PackageIdentity, ReaderIndexSource,
    ResolveError, ResolveErrorKind, ResolvedEdge, ResolvedGraph, ResolvedPackage, RootEdge,
    RootRequirement, resolve, resolve_with_allowed_effects,
};
pub use trust::TrustPolicy;
