mod accessors;
mod add_dependency;
mod checksum;
mod dependencies;
mod dependency_source;
mod loading;
mod lockfile;
mod lockfile_check;
mod lockfile_policy;
mod lockfile_registry;
mod manifest;
mod manifest_edit;
mod msvc;
mod package_keys;
mod path_dependency_checks;
mod publishable;
mod registries;
mod registry_packages;
mod registry_requirements;
mod report;
pub(crate) mod resolution;
mod resolved_lock;
mod strict;
mod types;
mod upgrade;
mod vendor;

pub use crate::codegen::BackendKind;
pub use crate::package_identity::{
    PackageName, PreReleaseIdentifier, Version, VersionConstraint, VersionError,
};
pub use crate::registry::RootRequirement;
pub use crate::target::{EntryContract, LinkerFlavor, RelocationModel, SymbolVisibility};
pub use add_dependency::{AddReport, AddRequest, add_dependency};
pub use loading::package_identity;
pub use lockfile::{ActusLock, LockedPackage, LockfileError};
pub use lockfile_check::check_lockfile;
pub(crate) use lockfile_policy::{LoadPolicy, MissingLockfile};
pub use lockfile_registry::{LockedEdge, LockedRegistryPackage, REGISTRY_SOURCE_PREFIX};
pub use manifest::OptimizationLevel;
pub use manifest::{BuildProfile, LibraryKind, RuntimeProfile, SourceLimitMode};
pub use publishable::{PublishableManifest, PublishedDependency, publishable_manifest};
pub(crate) use registry_packages::package_source_root;
pub use registry_requirements::{registry_requirements, registry_requirements_with_effects};
pub use report::ConfigurationFinding;
pub use resolved_lock::{
    LockReport, generate_resolved_lock, sync_resolved_lock, sync_resolved_lock_with_report,
};
pub use strict::StrictConfigurationError;
pub use types::{
    CompilerConfiguration, ConfigurationError, LinkLibrary, NativeBackendConfiguration,
    PackageIdentity, PackageKind,
};
pub use upgrade::{UpgradeChange, UpgradeReport, upgrade_and_lock};
pub use vendor::{VendorReport, vendor_archives};

#[cfg(test)]
mod tests;

pub(crate) use loading::manifest_path_in_directory;
pub(crate) use manifest::DEFAULT_EDITION;
pub(crate) use manifest::find_manifest;
pub(crate) use msvc::library_search_paths;
