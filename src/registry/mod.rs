mod cache;
mod index;
mod local;
mod remote;
mod resolve;
mod trust;

pub use cache::PackageCache;
pub use index::{PackageIndex, PackageRecord};
pub use local::{LocalRegistry, RegistryError};
pub use remote::{
    FetchError, FileTransport, HttpsTransport, IndexDependency, IndexEntry, IndexError,
    RegistryConfig, RegistryReader, RegistryTransport,
};
pub use resolve::{
    IndexSource, PackageIdentity, ReaderIndexSource, ResolveError, ResolveErrorKind, ResolvedEdge,
    ResolvedGraph, ResolvedPackage, RootEdge, resolve,
};
pub use trust::TrustPolicy;
