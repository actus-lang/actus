use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const LOCKFILE_VERSION: u32 = 3;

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
    pub runtime: super::manifest::RuntimeProfile,
    #[serde(default, skip_serializing_if = "source_limits_are_enabled")]
    pub source_limits: super::manifest::SourceLimitMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_checksum: Option<String>,
    #[serde(rename = "package")]
    pub packages: Vec<LockedPackage>,
}

#[derive(Debug)]
pub struct LockfileError(pub String);

fn source_limits_are_enabled(mode: &super::manifest::SourceLimitMode) -> bool {
    *mode == super::manifest::SourceLimitMode::Enabled
}

impl std::fmt::Display for LockfileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for LockfileError {}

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
            runtime: super::manifest::RuntimeProfile::Core,
            source_limits: super::manifest::SourceLimitMode::Enabled,
            runtime_version: None,
            runtime_checksum: None,
            packages,
        }
    }

    pub fn serialize(&self) -> Result<String, LockfileError> {
        toml::to_string_pretty(self).map_err(|error| LockfileError(error.to_string()))
    }

    pub fn parse(source: &str) -> Result<Self, LockfileError> {
        let lockfile = toml::from_str::<Self>(source)
            .map_err(|error| LockfileError(format!("cannot parse Actus.lock: {error}")))?;
        lockfile.validate_shape()?;
        Ok(lockfile)
    }

    pub fn generate_from_manifest(path: &Path) -> Result<Self, LockfileError> {
        let manifest =
            super::manifest::read(path).map_err(|error| LockfileError(error.to_string()))?;
        let graph =
            super::dependencies::resolve(path).map_err(|error| LockfileError(error.to_string()))?;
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
        if lockfile.runtime == super::manifest::RuntimeProfile::Std {
            let source_root = super::resolution::runtime_source_root(lockfile.runtime)
                .map_err(|error| LockfileError(error.to_string()))?;
            (lockfile.runtime_version, lockfile.runtime_checksum) =
                super::resolution::runtime_identity(lockfile.runtime, source_root.as_deref())
                    .map_err(|error| LockfileError(error.to_string()))?;
        }
        Ok(lockfile)
    }

    pub fn validate_against_manifest(&self, path: &Path) -> Result<(), LockfileError> {
        let expected = Self::generate_from_manifest(path)?;
        if self.runtime != expected.runtime
            || self.source_limits != expected.source_limits
            || self.runtime_version != expected.runtime_version
            || self.runtime_checksum != expected.runtime_checksum
            || self.packages != expected.packages
        {
            return Err(LockfileError(
                "Actus.lock is out of date: it does not match the dependencies in Actus.toml; run `actus lock` to update it"
                    .to_owned(),
            ));
        }
        Ok(())
    }

    pub fn sync(manifest_path: &Path) -> Result<PathBuf, LockfileError> {
        let lock_path = manifest_path.with_file_name("Actus.lock");
        let lockfile = Self::generate_from_manifest(manifest_path)?;
        let serialized = lockfile.serialize()?;
        std::fs::write(&lock_path, serialized).map_err(|error| {
            LockfileError(format!("cannot write `{}`: {error}", lock_path.display()))
        })?;
        Ok(lock_path)
    }

    fn validate_shape(&self) -> Result<(), LockfileError> {
        if self.lockfile_version != LOCKFILE_VERSION {
            return Err(LockfileError(format!(
                "unsupported Actus.lock version {}; expected {}",
                self.lockfile_version, LOCKFILE_VERSION
            )));
        }
        if self
            .packages
            .windows(2)
            .any(|packages| package_key(&packages[0]) > package_key(&packages[1]))
        {
            return Err(LockfileError(
                "Actus.lock packages must be sorted deterministically".to_owned(),
            ));
        }
        Ok(())
    }
}

fn package_key(package: &LockedPackage) -> (&str, &str, Option<&str>, Option<&str>) {
    (&package.name, &package.version, package.source.as_deref(), package.path.as_deref())
}
