use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::manifest;
use super::resolution::{build_settings, default_linker, resolve_manifest_target};
use super::types::{
    CompilerConfiguration, ConfigurationError, DEFAULT_RUN_ARTIFACT_PREFIX,
    LINKER_ENVIRONMENT_VARIABLE, PackageIdentity,
};
use super::{ActusLock, LoadPolicy, MissingLockfile};

impl CompilerConfiguration {
    pub fn from_environment() -> Self {
        let target = crate::target::TargetSpec::host()
            .expect("host target must have a valid target contract");
        let linker_flavor = target.linker_flavor();
        let entry_contract = target.entry_contract();
        let linker = std::env::var_os(LINKER_ENVIRONMENT_VARIABLE)
            .unwrap_or_else(|| default_linker(&target));
        Self {
            project_root: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            source_root: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join("src"),
            package_identity: crate::modules::aggregation::registry::STANDALONE_PACKAGE_IDENTITY
                .to_owned(),
            package_name: crate::modules::aggregation::registry::STANDALONE_PACKAGE_IDENTITY
                .to_owned(),
            dependency_roots: std::collections::BTreeMap::new(),
            canonical_packages: std::collections::BTreeMap::new(),
            dependency_versions: std::collections::BTreeMap::new(),
            target_spec_hash: target.spec_hash(),
            lockfile_checksum: None,
            time_provider: (entry_contract == super::EntryContract::Hosted)
                .then(crate::target::TimeProviderContract::hosted_default),
            target,
            profile: super::BuildProfile::Debug,
            profiles: manifest::ProfilesManifest::default(),
            linker,
            linker_explicit: std::env::var_os(LINKER_ENVIRONMENT_VARIABLE).is_some(),
            linker_script: None,
            linker_flavor,
            entry_contract,
            runtime: super::RuntimeProfile::Core,
            runtime_version: None,
            runtime_checksum: None,
            runtime_source_root: None,
            runtime_module_roots: std::collections::BTreeMap::new(),
            run_artifact_prefix: DEFAULT_RUN_ARTIFACT_PREFIX.to_owned(),
            native_backend: super::NativeBackendConfiguration::default(),
            source_limits: manifest::SourceLimitMode::default(),
            entry_symbol: None,
            package_kind: super::PackageKind::Program,
            library_paths: Vec::new(),
            libraries: Vec::new(),
        }
    }

    pub fn from_manifest(path: &Path) -> Result<Self, ConfigurationError> {
        Self::from_manifest_with_lockfile_policy(path, &LoadPolicy::require_without_registry())
    }

    pub fn from_manifest_read_only(path: &Path) -> Result<Self, ConfigurationError> {
        Self::from_manifest_with_lockfile_policy(path, &LoadPolicy::ignore_without_registry())
    }

    /// Loads the configuration of the manifest at `path`; `missing_lockfile`
    /// decides what a missing `Actus.lock` does.
    pub(crate) fn from_manifest_with_lockfile_policy(
        path: &Path,
        policy: &LoadPolicy,
    ) -> Result<Self, ConfigurationError> {
        // A failure belongs to this manifest unless it says that it is in
        // another manifest or in the environment.
        let in_manifest = |error: ConfigurationError| error.in_manifest(path);
        let manifest = manifest::read(path)?;
        let mut dependency_graph = super::dependencies::resolve(path).map_err(in_manifest)?;
        super::registry_packages::attach(path, &mut dependency_graph, policy)
            .map_err(in_manifest)?;
        let compiler_std_source_root = super::resolution::compiler_owned_std_canonical_root();
        validate_package_identities(
            path,
            &manifest,
            &dependency_graph,
            compiler_std_source_root.as_deref(),
        )
        .map_err(in_manifest)?;
        validate_lockfile(path, policy).map_err(in_manifest)?;
        let environment = Self::with_dependency_versions(&dependency_graph);
        build_from_manifest(path, manifest, dependency_graph, environment).map_err(in_manifest)
    }

    /// The configuration of a published version of a package, from the
    /// `Actus.toml` at `path` in its extracted archive. The archive holds no
    /// lockfile (REQ-PKG-0067), so the registry dependencies are resolved now,
    /// as `actus lock` resolves them for a consumer, and fetched through the
    /// sha256-verified cache, as a build fetches them. With an offline
    /// `context` only a registry that is a directory is read and only cached
    /// archives are used; anything else fails with the offline message.
    /// Nothing is written next to the manifest.
    ///
    /// REQ-PKG-0084
    pub(crate) fn from_archived_manifest(
        path: &Path,
        context: &crate::packages::registry::RegistryContext,
    ) -> Result<Self, ConfigurationError> {
        use crate::packages::registry::{IndexSource, OfflineIndexSource, ReaderIndexSource};
        let in_manifest = |error: ConfigurationError| error.in_manifest(path);
        let manifest = manifest::read(path)?;
        let source: &dyn IndexSource =
            if context.offline() { &OfflineIndexSource } else { &ReaderIndexSource };
        let lock = super::generate_resolved_lock(path, source)
            .map_err(|error| ConfigurationError::new(error.to_string()))?;
        let mut dependency_graph = super::dependencies::resolve(path).map_err(in_manifest)?;
        super::registry_packages::attach_resolved(path, &mut dependency_graph, &lock, context)
            .map_err(in_manifest)?;
        let compiler_std_source_root = super::resolution::compiler_owned_std_canonical_root();
        validate_package_identities(
            path,
            &manifest,
            &dependency_graph,
            compiler_std_source_root.as_deref(),
        )
        .map_err(in_manifest)?;
        let environment = Self::with_dependency_versions(&dependency_graph);
        build_from_manifest(path, manifest, dependency_graph, environment).map_err(in_manifest)
    }

    /// The environment's configuration with the versions of the packages of
    /// `graph`, which a configuration loaded from a manifest keeps.
    ///
    /// REQ-PKG-0086
    fn with_dependency_versions(graph: &super::dependencies::DependencyGraph) -> Self {
        Self {
            dependency_versions: dependency_versions(&graph.packages),
            ..Self::from_environment()
        }
    }

    pub fn from_current_manifest() -> Result<Self, ConfigurationError> {
        Self::from_current_manifest_with_lockfile_policy(&LoadPolicy::require_without_registry())
    }

    /// Like `from_current_manifest`, with the given policy for a missing lockfile.
    pub(crate) fn from_current_manifest_with_lockfile_policy(
        policy: &LoadPolicy,
    ) -> Result<Self, ConfigurationError> {
        let Some(path) = manifest::manifest_in_directory(Path::new(".")) else {
            return Ok(Self::from_environment());
        };
        Self::from_manifest_with_lockfile_policy(&path, policy)
    }

    pub fn from_input_path(path: &Path) -> Result<Self, ConfigurationError> {
        Self::from_input_path_with_lockfile_policy(path, &LoadPolicy::require_without_registry())
    }

    /// Like `from_input_path`, with the given policy for a missing lockfile.
    pub(crate) fn from_input_path_with_lockfile_policy(
        path: &Path,
        policy: &LoadPolicy,
    ) -> Result<Self, ConfigurationError> {
        let start = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
        let Some(manifest) = manifest::find_manifest(start) else {
            return Ok(Self::from_environment());
        };
        Self::from_manifest_with_lockfile_policy(&manifest, policy)
    }

    pub fn from_input_path_read_only(path: &Path) -> Result<Self, ConfigurationError> {
        let start = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
        let Some(manifest) = manifest::find_manifest(start) else {
            return Ok(Self::from_environment());
        };
        Self::from_manifest_with_lockfile_policy(&manifest, &LoadPolicy::ignore_without_registry())
    }
}

/// REQ-PKG-0059
fn build_from_manifest(
    path: &Path,
    manifest: manifest::ActusManifest,
    dependency_graph: super::dependencies::DependencyGraph,
    environment: CompilerConfiguration,
) -> Result<CompilerConfiguration, ConfigurationError> {
    let explicit_backend = manifest.build.backend.is_some();
    let compiler_owned_std = manifest::is_compiler_owned_std_manifest(path, &manifest);
    let (target, linker_flavor, entry_contract, linker, linker_explicit) =
        resolve_manifest_target(&manifest, &environment)?;
    let time_provider = resolve_time_provider(&manifest, entry_contract)?;
    let explicit_time_provider = manifest.build.time_provider.is_some();
    let runtime = manifest.build.runtime.unwrap_or_default();
    validate_runtime_profile(runtime, entry_contract)?;
    validate_runtime_dependency_alias(runtime, &dependency_graph.roots)?;
    let runtime_source_root = super::resolution::runtime_source_root(runtime)?;
    let (runtime_version, runtime_checksum) =
        super::resolution::runtime_identity(runtime, runtime_source_root.as_deref())?;
    let runtime_module_roots = super::resolution::runtime_module_roots(runtime, entry_contract)?;
    let manifest_directory = path.parent().unwrap_or_else(|| Path::new("."));
    let lockfile_checksum =
        super::checksum::file_checksum(&manifest_directory.join(manifest::LOCK_FILE_NAME)).ok();
    let source_root = validated_source_root(&manifest, manifest_directory)?;
    let (profile, native_backend, libraries, library_paths, linker_script) =
        build_settings(manifest.build, manifest.profile, &environment, manifest_directory);
    validate_explicit_backend(explicit_backend, &native_backend, &target)?;
    Ok(CompilerConfiguration {
        project_root: manifest_directory.to_path_buf(),
        source_root,
        package_identity: manifest_package_identity(&manifest.package.name, compiler_owned_std)?,
        package_name: manifest.package.name.clone(),
        dependency_roots: dependency_graph.roots,
        canonical_packages: dependency_graph.canonical_packages,
        target_spec_hash: target_spec_hash(explicit_time_provider, &target, time_provider.as_ref()),
        lockfile_checksum,
        target,
        time_provider,
        profile,
        profiles: manifest.profile,
        linker,
        linker_explicit,
        linker_script,
        linker_flavor,
        entry_contract,
        runtime,
        runtime_version,
        runtime_checksum,
        runtime_source_root,
        runtime_module_roots,
        native_backend,
        source_limits: manifest.package.source_limits.unwrap_or_default(),
        package_kind: super::PackageKind::from_manifest_value(manifest.package.kind.as_deref())?,
        entry_symbol: manifest.package.entry,
        library_paths,
        libraries,
        ..environment
    })
}

fn manifest_package_identity(
    name: &str,
    compiler_owned_std: bool,
) -> Result<String, ConfigurationError> {
    manifest::package_identity_name(name, compiler_owned_std)
}

/// The version of each dependency package by its canonical package: the
/// full name `<owner>/<name>` of a registry package, the manifest name of a
/// path package, as `canonical_packages` names them. A registry dependency
/// that no lockfile attached has no version yet and is left out.
///
/// REQ-PKG-0086
fn dependency_versions(
    packages: &[super::dependencies::DependencyPackage],
) -> BTreeMap<String, String> {
    packages
        .iter()
        .filter(|package| package.source_root.is_some() || package.path.is_some())
        .map(|package| {
            let canonical =
                if package.path.is_some() { &package.identity_name } else { &package.name };
            (canonical.clone(), package.version.clone())
        })
        .collect()
}

fn target_spec_hash(
    explicit_time_provider: bool,
    target: &crate::target::TargetSpec,
    time_provider: Option<&crate::target::TimeProviderContract>,
) -> String {
    time_provider_hash(explicit_time_provider, target, time_provider)
}

fn validate_explicit_backend(
    explicit: bool,
    backend: &super::NativeBackendConfiguration,
    target: &crate::target::TargetSpec,
) -> Result<(), ConfigurationError> {
    if explicit {
        backend
            .backend()
            .validate_target(target)
            .map_err(|error| ConfigurationError::new(error.to_string()).at_key("build.backend"))?;
    }
    Ok(())
}

fn resolve_time_provider(
    manifest: &manifest::ActusManifest,
    entry_contract: super::EntryContract,
) -> Result<Option<crate::target::TimeProviderContract>, ConfigurationError> {
    manifest
        .build
        .time_provider
        .clone()
        .map(crate::target::TimeProviderContract::validate)
        .transpose()
        .map_err(|error| ConfigurationError::new(error.to_string()).at_key("build.time_provider"))
        .map(|provider| {
            provider.or_else(|| {
                (entry_contract == super::EntryContract::Hosted)
                    .then(crate::target::TimeProviderContract::hosted_default)
            })
        })
}

fn time_provider_hash(
    explicit_time_provider: bool,
    target: &crate::target::TargetSpec,
    provider: Option<&crate::target::TimeProviderContract>,
) -> String {
    if explicit_time_provider {
        provider
            .expect("validated explicit time provider must be present")
            .spec_hash(&target.spec_hash())
    } else {
        target.spec_hash()
    }
}

fn validate_runtime_dependency_alias(
    runtime: manifest::RuntimeProfile,
    dependency_roots: &std::collections::BTreeMap<String, PathBuf>,
) -> Result<(), ConfigurationError> {
    if runtime == manifest::RuntimeProfile::Std && dependency_roots.contains_key("std") {
        return Err(ConfigurationError::new(
            super::path_dependency_checks::STD_KEY_MESSAGE.to_owned(),
        ));
    }
    Ok(())
}

fn validate_runtime_profile(
    runtime: manifest::RuntimeProfile,
    entry_contract: crate::target::EntryContract,
) -> Result<(), ConfigurationError> {
    let compatible = match runtime {
        manifest::RuntimeProfile::Core => true,
        manifest::RuntimeProfile::Std => true,
        manifest::RuntimeProfile::Freestanding => {
            matches!(entry_contract, crate::target::EntryContract::Freestanding)
        }
    };
    if compatible {
        return Ok(());
    }
    let target_kind = match entry_contract {
        crate::target::EntryContract::Hosted => "hosted",
        crate::target::EntryContract::Freestanding => "freestanding",
    };
    Err(ConfigurationError::coded(
        crate::diagnostics::STRICT_RUNTIME_TARGET_INCOMPATIBLE,
        format!("runtime profile `{runtime}` is incompatible with {target_kind} target"),
    )
    .at_key("build.runtime"))
}

fn validated_source_root(
    manifest: &manifest::ActusManifest,
    manifest_directory: &Path,
) -> Result<PathBuf, ConfigurationError> {
    let source_root = manifest::source_root(manifest, manifest_directory);
    if manifest.package.source_root.is_none() || source_root.is_dir() {
        return Ok(source_root);
    }
    Err(ConfigurationError::new(format!(
        "InvalidSourceRoot: Actus.toml package.source_root `{}` does not exist",
        source_root.display()
    ))
    .at_key("package.source_root"))
}

pub(crate) fn manifest_path_in_directory(path: &Path) -> Option<PathBuf> {
    manifest::manifest_in_directory(path)
}

pub fn package_identity(path: &Path) -> Result<PackageIdentity, ConfigurationError> {
    let manifest = manifest::read(path)?;
    let name = manifest::package_identity_name(
        &manifest.package.name,
        manifest::is_compiler_owned_std_manifest(path, &manifest),
    )?;
    Ok(PackageIdentity { name, version: manifest.package.version })
}

fn validate_package_identities(
    path: &Path,
    manifest: &manifest::ActusManifest,
    dependency_graph: &super::dependencies::DependencyGraph,
    compiler_std_source_root: Option<&Path>,
) -> Result<(), ConfigurationError> {
    let mut identities = BTreeMap::new();
    let root_source_root = std::fs::canonicalize(manifest::source_root(
        manifest,
        path.parent().unwrap_or_else(|| Path::new(".")),
    ))
    .ok();
    let root_is_compiler_std = root_source_root
        .as_deref()
        .zip(compiler_std_source_root)
        .is_some_and(|(root, compiler)| root == compiler)
        || manifest::is_compiler_owned_std_manifest(path, manifest);
    if root_is_compiler_std {
        return Ok(());
    }
    let root_identity =
        manifest::package_identity_name(&manifest.package.name, root_is_compiler_std)?;
    identities.insert(root_identity, root_source_root);
    for package in &dependency_graph.packages {
        let is_compiler_std = package
            .source_root
            .as_deref()
            .zip(compiler_std_source_root)
            .is_some_and(|(package_root, compiler_root)| package_root == compiler_root);
        let identity = manifest::package_identity_name(&package.identity_name, is_compiler_std)?;
        let source_root = package.source_root.clone();
        if let Some(previous_path) = identities.get(&identity) {
            if previous_path != &source_root {
                return Err(ConfigurationError::coded(
                    crate::diagnostics::STRICT_PACKAGE_IDENTITY_INVALID,
                    format!("package identity namespace `{identity}` is declared more than once"),
                ));
            }
        } else {
            identities.insert(identity, source_root);
        }
    }
    Ok(())
}

/// Validates `Actus.lock` next to the manifest at `path`. An existing lockfile
/// is always checked against the manifest. A missing one is handled by
/// `missing_lockfile`, and only when the project needs a lockfile at all.
fn validate_lockfile(path: &Path, policy: &LoadPolicy) -> Result<(), ConfigurationError> {
    let lock_path = path.with_file_name("Actus.lock");
    if !lock_path.is_file() {
        return handle_missing_lockfile(path, &lock_path, policy.missing_lockfile());
    }
    // A failure of the lockfile is reported on `Actus.lock`, not on the manifest.
    let lock_source = std::fs::read_to_string(&lock_path).map_err(|error| {
        ConfigurationError::new(format!("cannot read `{}`: {error}", lock_path.display()))
            .in_manifest(&lock_path)
    })?;
    ActusLock::parse(&lock_source)
        .and_then(|lock| lock.validate_against_manifest(path))
        .map_err(|error| error.into_configuration(&lock_path))
}

fn handle_missing_lockfile(
    path: &Path,
    lock_path: &Path,
    missing_lockfile: MissingLockfile,
) -> Result<(), ConfigurationError> {
    if missing_lockfile == MissingLockfile::Ignore {
        return Ok(());
    }
    let into_configuration = |error: super::LockfileError| error.into_configuration(lock_path);
    let expected = ActusLock::generate_path_lock(path).map_err(into_configuration)?;
    if !expected.is_needed() {
        return Ok(());
    }
    Err(into_configuration(ActusLock::missing()))
}
