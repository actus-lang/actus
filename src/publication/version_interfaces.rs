//! The two interfaces a publication compares (ADR-0139 [R12], [R13]): the one
//! of the version being published and the one of the earlier version. Each is
//! read from the compilation plans of its own version with every dependency
//! resolved, the way a consumer builds the package, so every type is the
//! declaration it resolves to (ADR-0108). Nothing falls back to the types as
//! they are written: a version that cannot be resolved stops the publication.

use std::collections::BTreeMap;
use std::path::Path;

use super::error::PublishError;
use crate::configuration::{CompilerConfiguration, LoadPolicy, manifest_path_in_directory};
use crate::modules::ModuleResolver;
use crate::packages::identity::Version;
use crate::packages::interface::{InterfaceError, PackageInterface, resolved_package_interface};
use crate::packages::registry::RegistryContext;
use crate::session::CompilationSession;

/// The interface of the package whose manifest is `manifest`, the version
/// being published, as `actus publish` records its hash in the index line.
/// Its dependencies are the ones the gate `check --strict` has just built
/// with: the lockfile next to the manifest and the packages it put in the
/// cache of `context`. They are read again and nothing is resolved or
/// downloaded; a dependency the interface needs and the cache lacks is an
/// error of the module that imports it, and the refusal is the gate
/// `interface`.
///
/// REQ-PKG-0048, REQ-PKG-0085
pub fn published_version_interface(
    manifest: &Path,
    context: &RegistryContext,
) -> Result<PackageInterface, PublishError> {
    let policy = LoadPolicy::ignore(context.clone());
    let configuration =
        CompilerConfiguration::from_manifest_with_lockfile_policy(manifest, &policy)
            .map_err(|error| refusal(format!("cannot load the package: {error}")))?;
    interface_of(&configuration).map_err(|error| refusal(error.to_string()))
}

/// The interface of the earlier version `label` whose archive is extracted in
/// `directory`. Its dependencies are resolved from its own `Actus.toml` by the
/// resolver and fetched through the cache a consumer uses
/// ([`CompilerConfiguration::from_archived_manifest`]). A dependency that
/// cannot be resolved or fetched, or a module that cannot be loaded, refuses
/// the publication with the version and the reason, which names the
/// dependency.
///
/// REQ-PKG-0084, REQ-PKG-0085
pub(super) fn earlier_version_interface(
    directory: &Path,
    label: &str,
    context: &RegistryContext,
) -> Result<PackageInterface, PublishError> {
    let manifest = manifest_path_in_directory(directory)
        .ok_or_else(|| refusal(format!("the archive of {label} holds no Actus.toml")))?;
    let configuration = CompilerConfiguration::from_archived_manifest(&manifest, context)
        .map_err(|error| refusal(format!("cannot resolve the dependencies of {label}: {error}")))?;
    interface_of(&configuration)
        .map_err(|error| refusal(format!("cannot read the interface of {label}: {error}")))
}

fn refusal(message: String) -> PublishError {
    PublishError::new("interface", message)
}

/// The interface read with the module roots of `configuration`, as a check of
/// the package resolves its modules.
fn interface_of(configuration: &CompilerConfiguration) -> Result<PackageInterface, InterfaceError> {
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_canonical_packages(configuration.canonical_packages(), configuration.package_name())
    .with_package_identity(configuration.package_identity(), configuration.source_root())
    .with_session(CompilationSession::new());
    resolved_package_interface(&resolver, &dependency_series(configuration)?)
}

/// The compatibility series of each dependency of the build, by canonical
/// package: the series of the version the lockfile or the fresh resolution
/// selected for a registry package, and of the manifest version of a path
/// package (REQ-PKG-0004 decides what a series is).
///
/// REQ-PKG-0086
fn dependency_series(
    configuration: &CompilerConfiguration,
) -> Result<BTreeMap<String, String>, InterfaceError> {
    configuration
        .dependency_versions()
        .iter()
        .map(|(package, version)| {
            Version::parse(version)
                .and_then(|version| version.compatibility_series())
                .map(|series| (package.clone(), series))
                .map_err(|error| InterfaceError {
                    module: package.clone(),
                    message: format!("the dependency version `{version}` has no series: {error}"),
                })
        })
        .collect()
}
