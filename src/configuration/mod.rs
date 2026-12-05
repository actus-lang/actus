mod accessors;
mod checksum;
mod dependencies;
mod dependency_source;
mod loading;
mod lockfile;
mod lockfile_policy;
mod lockfile_registry;
mod manifest;
mod msvc;
mod registries;
mod registry_packages;
mod registry_requirements;
mod report;
pub(crate) mod resolution;
mod resolved_lock;
mod strict;
mod types;

pub use crate::codegen::BackendKind;
pub use crate::package_identity::{
    PackageName, PreReleaseIdentifier, Version, VersionConstraint, VersionError,
};
pub use crate::registry::RootRequirement;
pub use crate::target::{EntryContract, LinkerFlavor, RelocationModel, SymbolVisibility};
pub use loading::package_identity;
pub use lockfile::{ActusLock, LockedPackage, LockfileError};
pub(crate) use lockfile_policy::{LoadPolicy, MissingLockfile};
pub use lockfile_registry::{LockedEdge, LockedRegistryPackage, REGISTRY_SOURCE_PREFIX};
pub use manifest::OptimizationLevel;
pub use manifest::{BuildProfile, LibraryKind, RuntimeProfile, SourceLimitMode};
pub use registry_requirements::registry_requirements;
pub use report::ConfigurationFinding;
pub use resolved_lock::{generate_resolved_lock, sync_resolved_lock};
pub use strict::StrictConfigurationError;
pub use types::{
    CompilerConfiguration, ConfigurationError, LinkLibrary, NativeBackendConfiguration,
    PackageIdentity,
};

#[cfg(test)]
mod tests;

pub(crate) use loading::manifest_path_in_directory;
pub(crate) use manifest::DEFAULT_EDITION;
pub(crate) use manifest::find_manifest;
pub(crate) use msvc::library_search_paths;
