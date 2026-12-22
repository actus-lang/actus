use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::registry_entries::{
    Identity, LockedRegistryPackage, normalize, out_of_date, validate_registry_packages,
};
use crate::configuration::ConfigurationError;
use crate::packages::integrity::is_sha256_checksum;

const LOCKFILE_VERSION: u32 = 4;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LockedPackage {
    pub name: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checksum: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ActusLock {
    pub lockfile_version: u32,
    pub runtime: crate::configuration::manifest::RuntimeProfile,
    #[serde(default, skip_serializing_if = "source_limits_are_enabled")]
    pub source_limits: crate::configuration::manifest::SourceLimitMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_checksum: Option<String>,
    #[serde(rename = "package")]
    pub packages: Vec<LockedPackage>,
    /// The registry packages of the build; see [`LockedRegistryPackage`].
    #[serde(default, rename = "registry_package", skip_serializing_if = "Vec::is_empty")]
    pub registry_packages: Vec<LockedRegistryPackage>,
}

/// A failure of the lockfile: what is wrong and which file it is reported on.
///
/// A problem of `Actus.lock` itself (it cannot be read, parsed or written, or it
/// is out of date) is reported on the lockfile. A problem that the manifest or
/// its dependencies cause while the lockfile is generated keeps the
/// configuration failure that describes it and is reported on the manifest.
#[derive(Debug)]
pub struct LockfileError {
    message: String,
    /// The byte offset in the lockfile, when the TOML parser gave one.
    offset: Option<usize>,
    /// The failure of the manifest or of the environment behind this one.
    configuration: Option<Box<ConfigurationError>>,
}

fn source_limits_are_enabled(mode: &crate::configuration::manifest::SourceLimitMode) -> bool {
    *mode == crate::configuration::manifest::SourceLimitMode::Enabled
}

impl std::fmt::Display for LockfileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for LockfileError {}

impl LockfileError {
    /// A failure of the lockfile itself, reported on `Actus.lock`.
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), offset: None, configuration: None }
    }

    /// A failure that the manifest at `manifest` causes, reported on the
    /// manifest.
    pub fn on_manifest(message: impl Into<String>, manifest: &Path) -> Self {
        Self::from_configuration(ConfigurationError::new(message), manifest)
    }

    fn from_configuration(error: ConfigurationError, manifest: &Path) -> Self {
        Self {
            message: error.to_string(),
            offset: None,
            configuration: Some(Box::new(error.in_manifest(manifest))),
        }
    }

    /// The configuration failure that describes this one: on the manifest or
    /// the environment when they caused it, otherwise on the lockfile at
    /// `lock_path`, with the code `E1800`.
    pub(in crate::configuration) fn into_configuration(
        self,
        lock_path: &Path,
    ) -> ConfigurationError {
        match self.configuration {
            Some(error) => *error,
            None => {
                ConfigurationError::new(self.message).at_offset(self.offset).in_manifest(lock_path)
            }
        }
    }

    /// The complete line to print for this failure of the lockfile at
    /// `lock_path`, without any `error: ` prefix.
    pub fn report(self, lock_path: &Path) -> String {
        self.into_configuration(lock_path).report()
    }
}

impl ActusLock {
    pub fn from_packages(mut packages: Vec<LockedPackage>) -> Self {
        packages.sort_by(|left, right| {
            (&left.name, &left.version, &left.source, &left.path).cmp(&(
                &right.name,
                &right.version,
                &right.source,
                &right.path,
            ))
        });
        Self {
            lockfile_version: LOCKFILE_VERSION,
            runtime: crate::configuration::manifest::RuntimeProfile::Core,
            source_limits: crate::configuration::manifest::SourceLimitMode::Enabled,
            runtime_version: None,
            runtime_checksum: None,
            packages,
            registry_packages: Vec::new(),
        }
    }

    /// The lockfile with `registry_packages` as its registry packages, in the
    /// deterministic order of the file.
    ///
    /// REQ-PKG-0033
    pub fn with_registry_packages(
        mut self,
        mut registry_packages: Vec<LockedRegistryPackage>,
    ) -> Self {
        registry_packages.sort_by(|left, right| {
            (&left.source, &left.package, &left.version).cmp(&(
                &right.source,
                &right.package,
                &right.version,
            ))
        });
        self.registry_packages = registry_packages;
        self
    }

    pub fn serialize(&self) -> Result<String, LockfileError> {
        toml::to_string_pretty(self).map_err(|error| LockfileError::new(error.to_string()))
    }

    /// Reads a lockfile. A lockfile whose version is not the current one is out
    /// of date, whatever else it holds.
    ///
    /// REQ-PKG-0002
    pub fn parse(source: &str) -> Result<Self, LockfileError> {
        if let Ok(VersionProbe { lockfile_version: Some(found) }) = toml::from_str(source) {
            check_version(found)?;
        }
        let lockfile = toml::from_str::<Self>(source).map_err(|error| {
            let mut failure =
                LockfileError::new(format!("cannot parse Actus.lock: {}", error.message()));
            failure.offset = error.span().map(|span| span.start);
            failure
        })?;
        lockfile.validate_shape()?;
        Ok(lockfile)
    }

    /// The lockfile of a manifest without registry dependencies: the runtime,
    /// the source limits and the `path` packages. A manifest with a registry
    /// dependency is an error here, because only a registry can resolve it:
    /// see `generate_resolved_lock`.
    ///
    /// REQ-PKG-0034
    pub fn generate_from_manifest(path: &Path) -> Result<Self, LockfileError> {
        let lockfile = Self::generate_path_lock(path)?;
        let unresolved = split_unresolved(&lockfile.packages).1;
        if let Some(first) = unresolved.first() {
            return Err(LockfileError::on_manifest(
                format!(
                    "the manifest has a registry dependency (`{}`); a lockfile for it needs a registry, which `actus lock` reads",
                    first.name
                ),
                path,
            ));
        }
        Ok(lockfile)
    }

    /// The lockfile of the manifest with each registry dependency standing
    /// as an unresolved entry. Only the validation and the resolution use it;
    /// it is never written.
    pub(in crate::configuration) fn generate_path_lock(path: &Path) -> Result<Self, LockfileError> {
        let manifest = crate::configuration::manifest::read(path)
            .map_err(|error| LockfileError::from_configuration(error, path))?;
        let graph = crate::configuration::dependencies::resolve(path)
            .map_err(|error| LockfileError::from_configuration(error, path))?;
        let packages = graph
            .packages
            .into_iter()
            .map(|package| LockedPackage {
                name: package.name,
                version: package.version,
                source: Some(if package.path.is_some() { "path" } else { "registry" }.to_owned()),
                path: package.path,
                checksum: package.checksum,
            })
            .collect();
        let mut lockfile = Self::from_packages(packages);
        lockfile.runtime = manifest.build.runtime.unwrap_or_default();
        lockfile.source_limits = manifest.package.source_limits.unwrap_or_default();
        if lockfile.runtime == crate::configuration::manifest::RuntimeProfile::Std {
            let source_root =
                crate::configuration::resolution::runtime_source_root(lockfile.runtime)
                    .map_err(|error| LockfileError::from_configuration(error, path))?;
            (lockfile.runtime_version, lockfile.runtime_checksum) =
                crate::configuration::resolution::runtime_identity(
                    lockfile.runtime,
                    source_root.as_deref(),
                )
                .map_err(|error| LockfileError::from_configuration(error, path))?;
        }
        Ok(lockfile)
    }

    /// Checks that the lockfile matches the manifest and the local packages
    /// it reaches, without reading any registry.
    ///
    /// The runtime, the source limits and the `path` packages must be what
    /// the manifests give, and no `[[package]]` entry may stand for a registry
    /// package. Registry dependencies must be resolved by `[[registry_package]]`
    /// entries: every requirement of the manifests must be met by the version
    /// of its entry, every edge by the version of its target, and no entry may
    /// be left over.
    ///
    /// REQ-PKG-0036, REQ-PKG-0037, REQ-PKG-0039
    pub fn validate_against_manifest(&self, path: &Path) -> Result<(), LockfileError> {
        let expected = Self::generate_path_lock(path)?;
        let (expected_paths, expected_unresolved) = split_unresolved(&expected.packages);
        let matches = self.runtime == expected.runtime
            && self.source_limits == expected.source_limits
            && self.runtime_version == expected.runtime_version
            && self.runtime_checksum == expected.runtime_checksum
            && self.packages.iter().collect::<Vec<_>>() == expected_paths;
        if !matches {
            return Err(Self::out_of_date_against_manifest());
        }
        if self.registry_packages.is_empty() {
            return match expected_unresolved.first() {
                None => Ok(()),
                Some(first) => Err(LockfileError::new(format!(
                    "Actus.lock does not resolve the registry dependency `{}`; run `actus lock` to update it",
                    first.name
                ))),
            };
        }
        self.validate_resolved(path)
    }

    fn out_of_date_against_manifest() -> LockfileError {
        LockfileError::new(
            "Actus.lock is out of date: it does not match the dependencies in Actus.toml; run `actus lock` to update it",
        )
    }

    /// REQ-PKG-0037
    fn validate_resolved(&self, path: &Path) -> Result<(), LockfileError> {
        let requirements = crate::configuration::dependencies::registry_requirements(path)
            .map_err(|error| LockfileError::from_configuration(error, path))?;
        let mut reached: std::collections::BTreeSet<Identity> = std::collections::BTreeSet::new();
        let mut pending = Vec::new();
        for requirement in &requirements {
            let identity = (normalize(&requirement.registry_url), requirement.package.to_string());
            let entry =
                self.registry_entry(&identity).ok_or_else(Self::out_of_date_against_manifest)?;
            check_requirement(&requirement.requirement, entry, &requirement.local_name)?;
            pending.push(identity);
        }
        while let Some(identity) = pending.pop() {
            if !reached.insert(identity.clone()) {
                continue;
            }
            let Some(entry) = self.registry_entry(&identity) else { continue };
            for edge in &entry.dependencies {
                let target = self
                    .registry_entry(&edge.target())
                    .ok_or_else(Self::out_of_date_against_manifest)?;
                let requirement =
                    crate::packages::identity::VersionConstraint::parse(&edge.requirement)
                        .map_err(|error| out_of_date(error.to_string()))?;
                check_requirement(&requirement, target, &edge.name)?;
                pending.push(edge.target());
            }
        }
        if reached.len() != self.registry_packages.len() {
            return Err(out_of_date(
                "it holds registry packages that no dependency reaches".to_owned(),
            ));
        }
        Ok(())
    }

    fn registry_entry(&self, identity: &Identity) -> Option<&LockedRegistryPackage> {
        self.registry_packages.iter().find(|entry| &entry.identity() == identity)
    }

    pub fn sync(manifest_path: &Path) -> Result<PathBuf, LockfileError> {
        let lock_path = manifest_path.with_file_name("Actus.lock");
        Self::generate_from_manifest(manifest_path)?.write(&lock_path)?;
        Ok(lock_path)
    }

    /// Writes this lockfile to `lock_path`.
    pub(crate) fn write(&self, lock_path: &Path) -> Result<(), LockfileError> {
        std::fs::write(lock_path, self.serialize()?).map_err(|error| {
            LockfileError::new(format!("cannot write `{}`: {error}", lock_path.display()))
        })
    }

    /// True when the project has something to lock, so it needs an
    /// `Actus.lock`: at least one package, the `std` runtime, or
    /// `source_limits = "limitless"` (the lockfile records that setting). A
    /// `core` or `freestanding` project without dependencies and with the
    /// default source limits locks nothing and needs no lockfile.
    pub fn is_needed(&self) -> bool {
        !self.packages.is_empty()
            || !self.registry_packages.is_empty()
            || self.runtime == crate::configuration::manifest::RuntimeProfile::Std
            || self.source_limits == crate::configuration::manifest::SourceLimitMode::Limitless
    }

    /// The failure of a needed `Actus.lock` that does not exist, reported on
    /// the lockfile.
    pub(in crate::configuration) fn missing() -> LockfileError {
        LockfileError::new("Actus.lock is missing; run `actus lock` to create it")
    }

    /// REQ-PKG-0001, REQ-PKG-0002
    fn validate_shape(&self) -> Result<(), LockfileError> {
        check_version(self.lockfile_version)?;
        let runtime = self.runtime_checksum.iter().map(|checksum| ("the std runtime", checksum));
        let packages = self
            .packages
            .iter()
            .filter_map(|package| Some((package.name.as_str(), package.checksum.as_ref()?)));
        for (owner, checksum) in runtime.chain(packages) {
            if !is_sha256_checksum(checksum) {
                return Err(LockfileError::new(format!(
                    "Actus.lock is out of date: the checksum `{checksum}` of `{owner}` is not of the form `sha256:<64 hex digits>`; run `actus lock` to update it"
                )));
            }
        }
        validate_registry_packages(&self.registry_packages)?;
        if self
            .packages
            .windows(2)
            .any(|packages| package_key(&packages[0]) > package_key(&packages[1]))
        {
            return Err(LockfileError::new("Actus.lock packages must be sorted deterministically"));
        }
        Ok(())
    }
}

/// The version of a lockfile, read before the rest of it.
#[derive(Deserialize)]
struct VersionProbe {
    lockfile_version: Option<u32>,
}

/// A lockfile of any version but the current one is out of date.
///
/// REQ-PKG-0002
fn check_version(found: u32) -> Result<(), LockfileError> {
    if found == LOCKFILE_VERSION {
        return Ok(());
    }
    Err(LockfileError::new(format!(
        "Actus.lock is out of date: it has lockfile version {found}, expected {LOCKFILE_VERSION}; run `actus lock` to update it"
    )))
}

fn package_key(package: &LockedPackage) -> (&str, &str, Option<&str>, Option<&str>) {
    (&package.name, &package.version, package.source.as_deref(), package.path.as_deref())
}

/// The packages that are recorded for a local path, and the registry packages
/// that are only recorded by name, in their order.
fn split_unresolved(packages: &[LockedPackage]) -> (Vec<&LockedPackage>, Vec<&LockedPackage>) {
    packages.iter().partition(|package| package.source.as_deref() != Some("registry"))
}

fn check_requirement(
    requirement: &crate::packages::identity::VersionConstraint,
    entry: &LockedRegistryPackage,
    local_name: &str,
) -> Result<(), LockfileError> {
    let version = crate::packages::identity::Version::parse(&entry.version)
        .map_err(|error| out_of_date(error.to_string()))?;
    if requirement.matches(&version) {
        return Ok(());
    }
    Err(out_of_date(format!(
        "`{local_name}` requires `{}` of `{}`, but it is locked at {}",
        requirement, entry.package, entry.version
    )))
}
