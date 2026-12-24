use std::fmt::{Display, Formatter};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::configuration::CompilerConfiguration;

const ACTMETA_FORMAT_VERSION: u32 = 6;

#[derive(Debug)]
pub struct BuildGraphError(String);

impl Display for BuildGraphError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for BuildGraphError {}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct UnitMetadata {
    format_version: u32,
    pub unit: String,
    pub compiler_version: String,
    pub toolchain_hash: String,
    pub backend: String,
    pub target_triple: String,
    pub target_spec_hash: String,
    pub lockfile_checksum: Option<String>,
    pub profile: String,
    /// The optimization level the profile resolved to (ADR-0114); a profile
    /// table can override it, so the profile name alone does not decide it.
    pub optimization: String,
    pub backend_identity: String,
    pub runtime: String,
    pub source_limits: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_checksum: Option<String>,
}

impl UnitMetadata {
    pub fn for_configuration(
        unit: impl Into<String>,
        configuration: &CompilerConfiguration,
    ) -> Self {
        Self {
            format_version: ACTMETA_FORMAT_VERSION,
            unit: unit.into(),
            compiler_version: env!("CARGO_PKG_VERSION").to_owned(),
            toolchain_hash: option_env!("ACTUS_TOOLCHAIN_HASH").unwrap_or("development").to_owned(),
            backend: configuration.native_backend().backend().name().to_owned(),
            target_triple: configuration.target().triple().to_string(),
            target_spec_hash: configuration.target_spec_hash().to_owned(),
            lockfile_checksum: configuration.lockfile_checksum().map(str::to_owned),
            profile: configuration.profile().directory_name().to_owned(),
            optimization: configuration.native_backend().optimization_level().name().to_owned(),
            backend_identity: backend_identity(configuration.native_backend().backend().name()),
            runtime: configuration.runtime_profile().to_string(),
            source_limits: source_limit_name(configuration.source_limit_mode()).to_owned(),
            runtime_version: configuration.runtime_version().map(str::to_owned),
            runtime_checksum: configuration.runtime_checksum().map(str::to_owned),
        }
    }

    fn matches_configuration(&self, configuration: &CompilerConfiguration) -> bool {
        self.format_version == ACTMETA_FORMAT_VERSION
            && self.compiler_version == env!("CARGO_PKG_VERSION")
            && self.toolchain_hash == option_env!("ACTUS_TOOLCHAIN_HASH").unwrap_or("development")
            && self.backend == configuration.native_backend().backend().name()
            && self.target_triple == configuration.target().triple().to_string()
            && self.target_spec_hash == configuration.target_spec_hash()
            && self.lockfile_checksum.as_deref() == configuration.lockfile_checksum()
            && self.profile == configuration.profile().directory_name()
            && self.optimization == configuration.native_backend().optimization_level().name()
            && self.backend_identity
                == backend_identity(configuration.native_backend().backend().name())
            && self.runtime == configuration.runtime_profile().to_string()
            && self.source_limits == source_limit_name(configuration.source_limit_mode())
            && self.runtime_version.as_deref() == configuration.runtime_version()
            && self.runtime_checksum.as_deref() == configuration.runtime_checksum()
    }

    fn read(path: &Path) -> Result<Self, BuildGraphError> {
        let source = fs::read_to_string(path).map_err(|error| {
            BuildGraphError(format!("cannot read `{}`: {error}", path.display()))
        })?;
        toml::from_str(&source)
            .map_err(|error| BuildGraphError(format!("cannot parse `{}`: {error}", path.display())))
    }
}

fn backend_identity(backend: &str) -> String {
    match backend {
        "llvm" => option_env!("ACTUS_LLVM_IDENTITY").unwrap_or("llvm-sys-231.0.0").to_owned(),
        "cranelift" => {
            option_env!("ACTUS_CRANELIFT_IDENTITY").unwrap_or("cranelift-0.137.0").to_owned()
        }
        other => format!("unknown-{other}"),
    }
}

fn source_limit_name(mode: crate::configuration::SourceLimitMode) -> &'static str {
    match mode {
        crate::configuration::SourceLimitMode::Enabled => "enabled",
        crate::configuration::SourceLimitMode::Limitless => "limitless",
    }
}

/// The file that a build writes beside `artifact`: the whole file name of the artifact and
/// `extension`, so two artifacts never share one.
///
/// REQ-CLI-0037
fn sidecar_path(artifact: &Path, extension: &str) -> PathBuf {
    let mut name = artifact.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(extension);
    artifact.with_file_name(name)
}

/// The metadata of `artifact`: the target and the configuration that it was built for.
pub fn metadata_path(artifact: &Path) -> PathBuf {
    sidecar_path(artifact, "actmeta")
}

/// The list of the symbols that `artifact` defines.
pub fn symbols_path(artifact: &Path) -> PathBuf {
    sidecar_path(artifact, "symbols")
}

pub fn write_metadata(
    artifact: &Path,
    configuration: &CompilerConfiguration,
) -> Result<(), BuildGraphError> {
    let unit = artifact.file_stem().and_then(|name| name.to_str()).ok_or_else(|| {
        BuildGraphError(format!("artifact `{}` has no valid unit name", artifact.display()))
    })?;
    let path = metadata_path(artifact);
    let metadata = UnitMetadata::for_configuration(unit, configuration);
    let source = toml::to_string(&metadata)
        .map_err(|error| BuildGraphError(format!("cannot encode `{}`: {error}", path.display())))?;
    fs::write(&path, source)
        .map_err(|error| BuildGraphError(format!("cannot write `{}`: {error}", path.display())))
}

pub fn invalidate_stale_artifact(
    artifact: &Path,
    configuration: &CompilerConfiguration,
) -> Result<(), BuildGraphError> {
    invalidate_stale_artifact_at(artifact, configuration, &configuration.capsula_target_directory())
}

fn invalidate_stale_artifact_at(
    artifact: &Path,
    configuration: &CompilerConfiguration,
    target_directory: &Path,
) -> Result<(), BuildGraphError> {
    if !artifact.starts_with(target_directory) {
        return Ok(());
    }
    let metadata = metadata_path(artifact);
    let compatible = metadata.exists()
        && UnitMetadata::read(&metadata)
            .map(|value| value.matches_configuration(configuration))
            .unwrap_or(false);
    if compatible {
        return Ok(());
    }
    let place = crate::scratch::named_file(artifact).map_err(|error| {
        BuildGraphError(format!("cannot write `{}`: {error}", artifact.display()))
    })?;
    for path in [&place, &symbols_path(artifact), &metadata_path(artifact)] {
        remove_if_present(path)?;
    }
    Ok(())
}

fn remove_if_present(path: &Path) -> Result<(), BuildGraphError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            Err(BuildGraphError(format!("cannot invalidate `{}`: {error}", path.display())))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{UnitMetadata, invalidate_stale_artifact_at, metadata_path};
    use crate::configuration::CompilerConfiguration;

    #[test]
    fn metadata_contains_the_target_spec_hash() {
        let configuration = CompilerConfiguration::from_environment();
        let metadata = UnitMetadata::for_configuration("sample", &configuration);
        assert_eq!(metadata.target_spec_hash, configuration.target_spec_hash());
        assert_eq!(metadata.optimization, "none");
        assert_eq!(metadata.backend, configuration.native_backend().backend().name());
        assert_eq!(metadata.target_triple, configuration.target().triple().to_string());
        assert_eq!(metadata.runtime, configuration.runtime_profile().to_string());
        assert_eq!(metadata.source_limits, "enabled");
        assert_eq!(metadata.runtime_version.as_deref(), configuration.runtime_version());
        assert_eq!(metadata.runtime_checksum.as_deref(), configuration.runtime_checksum());
    }

    #[test]
    fn writes_round_trippable_metadata_for_a_capsula_artifact() {
        let configuration = CompilerConfiguration::from_environment();
        let root =
            std::env::temp_dir().join(format!("actus-build-graph-metadata-{}", std::process::id()));
        let artifact = root.join("debug/host/metadata.obj");
        fs::create_dir_all(artifact.parent().expect("artifact parent"))
            .expect("create artifact dir");
        fs::write(&artifact, b"object").expect("write artifact");
        super::write_metadata(&artifact, &configuration).expect("write metadata");
        let metadata = UnitMetadata::read(&metadata_path(&artifact)).expect("read metadata");
        assert_eq!(metadata.unit, "metadata");
        assert_eq!(metadata.target_spec_hash, configuration.target_spec_hash());
        assert_eq!(metadata.backend, configuration.native_backend().backend().name());
        assert_eq!(metadata.runtime, configuration.runtime_profile().to_string());
        assert_eq!(metadata.source_limits, "enabled");
        assert_eq!(metadata.runtime_version.as_deref(), configuration.runtime_version());
        assert_eq!(metadata.runtime_checksum.as_deref(), configuration.runtime_checksum());
        let _ = fs::remove_file(&artifact);
        let _ = fs::remove_file(metadata_path(&artifact));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn stale_target_metadata_invalidates_generated_artifacts() {
        let configuration = CompilerConfiguration::from_environment();
        let root =
            std::env::temp_dir().join(format!("actus-build-graph-stale-{}", std::process::id()));
        let target_directory = root.join("debug/host");
        let artifact = target_directory.join("stale.obj");
        let metadata = metadata_path(&artifact);
        fs::create_dir_all(artifact.parent().expect("artifact parent"))
            .expect("create artifact dir");
        fs::write(&artifact, b"stale").expect("write artifact");
        fs::write(&metadata, "format_version = 1\ntarget_spec_hash = \"stale\"\n")
            .expect("write stale metadata");
        invalidate_stale_artifact_at(&artifact, &configuration, &target_directory)
            .expect("invalidation should succeed");
        assert!(!artifact.exists());
        assert!(!metadata.exists());
        let _ = fs::remove_dir_all(root);
    }
}
