use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::types::{CompilerConfiguration, PackageKind};
use super::{BackendKind, BuildProfile, ConfigurationError, RuntimeProfile, SourceLimitMode};
use crate::target::{EntryContract, LinkerFlavor, TargetSpec, TimeProviderContract};

impl CompilerConfiguration {
    pub fn source_root(&self) -> &Path {
        &self.source_root
    }

    /// The package name as the manifest writes it, which names the modules of
    /// the program in native symbols (REQ-CG-0018).
    pub fn package_name(&self) -> &str {
        &self.package_name
    }

    pub fn package_identity(&self) -> &str {
        &self.package_identity
    }

    pub fn project_root(&self) -> &Path {
        &self.project_root
    }

    pub fn has_manifest(&self) -> bool {
        self.project_root.join(super::manifest::MANIFEST_FILE_NAME).is_file()
    }

    /// The root file of the package: `main.act` of a program and `lib.act` of
    /// a library, inside the source root.
    ///
    /// REQ-PKG-0060
    pub fn default_entry_path(&self) -> PathBuf {
        self.source_root.join(self.package_kind.root_file_name())
    }

    pub const fn package_kind(&self) -> PackageKind {
        self.package_kind
    }

    /// The failure of `actus run` or `actus build` (`action` is `run` or
    /// `build`) on a library, which has no entry verb: `E1807`, at the `kind`
    /// key of the manifest. `None` for a program.
    ///
    /// REQ-PKG-0061, REQ-PKG-0065
    pub fn library_refusal(&self, action: &str) -> Option<ConfigurationError> {
        (self.package_kind == PackageKind::Library).then(|| {
            ConfigurationError::coded(
                crate::diagnostics::DiagnosticCode::LIBRARY_HAS_NO_ENTRY_VERB.as_str(),
                format!(
                    "`{}` is a library (kind = \"library\"): it has no main verb to {action}",
                    self.package_identity
                ),
            )
            .at_key("package.kind")
            .in_manifest(&self.project_root.join(super::manifest::MANIFEST_FILE_NAME))
        })
    }

    pub fn dependency_roots(&self) -> &std::collections::BTreeMap<String, PathBuf> {
        &self.dependency_roots
    }

    /// The canonical package of each local dependency name, which names the
    /// package in native symbols (REQ-CG-0018).
    pub fn canonical_packages(&self) -> &std::collections::BTreeMap<String, String> {
        &self.canonical_packages
    }

    /// The version of each dependency package of the build, by its canonical
    /// package: what the lockfile or a fresh resolution selected for a
    /// registry package, the manifest version of a path package.
    ///
    /// REQ-PKG-0086
    pub fn dependency_versions(&self) -> &std::collections::BTreeMap<String, String> {
        &self.dependency_versions
    }

    pub fn linker(&self) -> &OsStr {
        &self.linker
    }

    pub const fn linker_is_explicit(&self) -> bool {
        self.linker_explicit
    }

    pub fn linker_script(&self) -> Option<&Path> {
        self.linker_script.as_deref()
    }

    pub const fn linker_flavor(&self) -> LinkerFlavor {
        self.linker_flavor
    }

    pub const fn entry_contract(&self) -> EntryContract {
        self.entry_contract
    }

    pub const fn runtime_profile(&self) -> RuntimeProfile {
        self.runtime
    }

    pub fn runtime_version(&self) -> Option<&str> {
        self.runtime_version.as_deref()
    }

    pub fn runtime_checksum(&self) -> Option<&str> {
        self.runtime_checksum.as_deref()
    }

    pub fn runtime_source_root(&self) -> Option<&Path> {
        self.runtime_source_root.as_deref()
    }

    pub fn runtime_module_roots(&self) -> &std::collections::BTreeMap<String, PathBuf> {
        &self.runtime_module_roots
    }

    pub const fn host_runtime_enabled(&self) -> bool {
        matches!(self.entry_contract, EntryContract::Hosted)
    }

    pub fn run_artifact_prefix(&self) -> &str {
        &self.run_artifact_prefix
    }

    pub fn native_backend(&self) -> &super::NativeBackendConfiguration {
        &self.native_backend
    }

    pub const fn source_limit_mode(&self) -> SourceLimitMode {
        self.source_limits
    }

    /// The entry verb the manifest names. A library names none.
    pub fn entry_symbol(&self) -> Option<&str> {
        self.entry_symbol.as_deref()
    }

    pub fn libraries(&self) -> &[super::LinkLibrary] {
        &self.libraries
    }

    pub fn library_paths(&self) -> &[PathBuf] {
        &self.library_paths
    }

    pub fn target(&self) -> &TargetSpec {
        &self.target
    }

    pub fn target_spec_hash(&self) -> &str {
        &self.target_spec_hash
    }

    pub fn lockfile_checksum(&self) -> Option<&str> {
        self.lockfile_checksum.as_deref()
    }

    pub fn time_provider(&self) -> Option<&TimeProviderContract> {
        self.time_provider.as_ref()
    }

    pub const fn profile(&self) -> BuildProfile {
        self.profile
    }

    pub fn with_profile(mut self, profile: BuildProfile) -> Self {
        self.profile = profile;
        self.native_backend = self
            .native_backend
            .with_optimization_level(super::resolution::optimization_level(profile, self.profiles));
        self
    }

    pub fn with_backend(mut self, backend: BackendKind) -> Result<Self, ConfigurationError> {
        backend
            .validate_target(&self.target)
            .map_err(|error| ConfigurationError::new(error.to_string()))?;
        self.native_backend = self.native_backend.with_backend(backend);
        Ok(self)
    }

    pub fn capsula_target_directory(&self) -> PathBuf {
        self.project_root
            .join("capsula")
            .join(self.profile.directory_name())
            .join(self.target.triple().to_string())
    }
}
