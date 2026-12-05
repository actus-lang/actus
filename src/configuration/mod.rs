mod accessors;
mod checksum;
mod constraint;
mod dependencies;
mod dependency_source;
mod loading;
mod lockfile;
mod lockfile_policy;
mod lockfile_registry;
mod manifest;
mod msvc;
mod package_name;
mod registries;
mod registry_packages;
mod registry_requirements;
mod report;
pub(crate) mod resolution;
mod strict;
mod types;
mod version;

pub use crate::codegen::BackendKind;
pub use crate::target::{EntryContract, LinkerFlavor, RelocationModel, SymbolVisibility};
pub use constraint::VersionConstraint;
pub use loading::package_identity;
pub use lockfile::{ActusLock, LockedPackage, LockfileError};
pub(crate) use lockfile_policy::MissingLockfile;
pub use lockfile_registry::{LockedEdge, LockedRegistryPackage, REGISTRY_SOURCE_PREFIX};
pub use manifest::OptimizationLevel;
pub use manifest::{BuildProfile, LibraryKind, RuntimeProfile, SourceLimitMode};
pub use package_name::PackageName;
pub(crate) use package_name::is_module_name;
pub(crate) use registries::DEFAULT_REGISTRY_URL;
pub use registry_requirements::{RootRequirement, registry_requirements};
pub use report::ConfigurationFinding;
pub use strict::StrictConfigurationError;
pub use types::{
    CompilerConfiguration, ConfigurationError, LinkLibrary, NativeBackendConfiguration,
    PackageIdentity,
};
pub use version::{PreReleaseIdentifier, Version, VersionError};

#[cfg(test)]
mod tests;

pub(crate) use loading::manifest_path_in_directory;
pub(crate) use manifest::DEFAULT_EDITION;
pub(crate) use manifest::find_manifest;
pub(crate) use msvc::library_search_paths;
