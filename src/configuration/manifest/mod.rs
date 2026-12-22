mod dependency_source;
mod edit;
mod model;
mod package_keys;
mod publishable;
mod registries;

pub(crate) use dependency_source::{DependencySource, RegistryDependency, dependency_sources};
pub(crate) use edit::{add_dependency_line, set_dependency_version, set_vendor_directory};
#[cfg(test)]
pub(crate) use model::validate;
pub(crate) use model::{
    ActusManifest, BuildManifest, DEFAULT_EDITION, LOCK_FILE_NAME, MANIFEST_FILE_NAME,
    ProfilesManifest, find_manifest, is_compiler_owned_std_manifest, manifest_in_directory,
    package_identity_name, read, read_with_compiler_std, source_root,
};
pub use model::{BuildProfile, LibraryKind, OptimizationLevel, RuntimeProfile, SourceLimitMode};
pub use publishable::{PublishableManifest, PublishedDependency, publishable_manifest};
pub(crate) use registries::{DEFAULT_REGISTRY_URL, registry_base_url};
