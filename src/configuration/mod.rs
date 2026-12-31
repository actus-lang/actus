mod accessors;
mod checksum;
mod dependencies;
mod loading;
mod lockfile;
mod manifest;
mod msvc;
mod report;
pub(crate) mod resolution;
mod strict;
mod types;

pub use crate::codegen::BackendKind;
pub use crate::packages::identity::{
    PackageName, PreReleaseIdentifier, Version, VersionConstraint, VersionError,
};
pub use crate::packages::registry::RootRequirement;
pub use crate::target::{EntryContract, LinkerFlavor, RelocationModel, SymbolVisibility};
pub use dependencies::{AddReport, AddRequest, add_dependency};
pub use dependencies::{VendorReport, vendor_archives};
pub use dependencies::{registry_requirements, registry_requirements_with_effects};
pub use loading::package_identity;
pub use lockfile::check_lockfile;
pub use lockfile::{ActusLock, LockedPackage, LockfileError};
pub(crate) use lockfile::{LoadPolicy, MissingLockfile};
pub use lockfile::{
    LockReport, generate_resolved_lock, sync_resolved_lock, sync_resolved_lock_with_report,
};
pub use lockfile::{LockedEdge, LockedRegistryPackage, REGISTRY_SOURCE_PREFIX};
pub use lockfile::{UpgradeChange, UpgradeReport, upgrade_and_lock};
pub use manifest::OptimizationLevel;
pub use manifest::{BuildProfile, LibraryKind, RuntimeProfile, SourceLimitMode};
pub use manifest::{PublishableManifest, PublishedDependency, publishable_manifest};
pub use report::ConfigurationFinding;
pub use strict::StrictConfigurationError;
pub use types::{
    CompilerConfiguration, ConfigurationError, LinkLibrary, NativeBackendConfiguration,
    PackageIdentity, PackageKind,
};

#[cfg(test)]
mod tests;

pub(crate) use loading::manifest_path_in_directory;
pub(crate) use manifest::DEFAULT_EDITION;
pub(crate) use manifest::find_manifest;
pub(crate) use msvc::library_search_paths;
