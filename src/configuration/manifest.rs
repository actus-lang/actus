use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::ConfigurationError;
use super::dependency_source::DependencySpec;
pub use crate::package_identity::RuntimeProfile;

pub(crate) const MANIFEST_FILE_NAME: &str = "Actus.toml";
pub(crate) const LOCK_FILE_NAME: &str = "Actus.lock";
pub(crate) const DEFAULT_EDITION: &str = "alpha";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ActusManifest {
    pub(crate) package: PackageManifest,
    #[serde(default)]
    pub(crate) dependencies: std::collections::BTreeMap<String, DependencySpec>,
    /// Registry names and their base URLs (ADR-0139 rule R5).
    /// The directory of vendored archives (ADR-0139 rule R10).
    pub(crate) vendor: Option<VendorManifest>,
    #[serde(default)]
    pub(crate) registries: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) build: BuildManifest,
    #[serde(default)]
    pub(crate) profile: ProfilesManifest,
    #[serde(default)]
    pub(crate) runtime: Option<RuntimeManifest>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VendorManifest {
    pub(crate) directory: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PackageManifest {
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) edition: Option<String>,
    pub(crate) entry: Option<String>,
    /// `"program"` (the default) or `"library"` (ADR-0140, REQ-PKG-0059).
    pub(crate) kind: Option<String>,
    pub(crate) source_root: Option<String>,
    pub(crate) source_limits: Option<SourceLimitMode>,
    /// The lowest compiler version that builds the package, written in the
    /// index line when the package is published (ADR-0139 rule R11).
    pub(crate) minimum_compiler: Option<String>,
    /// The removed `[package] dependencies` key: naming it is an error that
    /// shows where dependencies are declared.
    #[serde(rename = "dependencies")]
    #[allow(dead_code)] // only to name the key; reading it is always an error
    pub(crate) removed_dependencies: Option<RemovedPackageDependencies>,
}

/// The value of the removed `[package] dependencies` key. It never reads: any
/// value is a configuration error.
///
/// REQ-PKG-0009
pub(crate) enum RemovedPackageDependencies {}

impl<'de> Deserialize<'de> for RemovedPackageDependencies {
    fn deserialize<D: serde::Deserializer<'de>>(_deserializer: D) -> Result<Self, D::Error> {
        Err(serde::de::Error::custom(
            "`[package] dependencies` is not a manifest key; declare dependencies in `[dependencies]` as `<name> = { package = \"<owner>/<name>\", version = \"<requirement>\" }` or `<name> = { path = \"<directory>\" }`",
        ))
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceLimitMode {
    #[default]
    Enabled,
    Limitless,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BuildManifest {
    pub(crate) backend: Option<crate::codegen::BackendKind>,
    pub(crate) runtime: Option<RuntimeProfile>,
    pub(crate) target: Option<String>,
    pub(crate) profile: Option<BuildProfile>,
    pub(crate) linker: Option<String>,
    pub(crate) linker_script: Option<String>,
    pub(crate) linker_flavor: Option<crate::target::LinkerFlavor>,
    pub(crate) entry_contract: Option<crate::target::EntryContract>,
    pub(crate) native_module: Option<String>,
    pub(crate) position_independent: Option<bool>,
    pub(crate) verify_no_float_ir: Option<bool>,
    pub(crate) time_provider: Option<crate::target::TimeProviderManifest>,
    #[serde(default)]
    pub(crate) library_paths: Vec<String>,
    #[serde(default)]
    pub(crate) libraries: Vec<LibraryManifest>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RuntimeManifest {
    pub(crate) kind: RuntimePackageKind,
    #[serde(default)]
    pub(crate) modules: Vec<RuntimeModuleManifest>,
}

#[derive(Clone, Copy, Deserialize, Debug, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RuntimePackageKind {
    Builtin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RuntimeModuleManifest {
    pub(crate) name: String,
    pub(crate) path: String,
    #[serde(default)]
    pub(crate) targets: Vec<RuntimeTargetClass>,
}

#[derive(Clone, Copy, Deserialize, Debug, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RuntimeTargetClass {
    TargetNeutral,
    Hosted,
    Freestanding,
    Embedded,
}

impl RuntimeTargetClass {
    pub(crate) fn applies_to(self, entry_contract: crate::target::EntryContract) -> bool {
        matches!(
            (self, entry_contract),
            (Self::TargetNeutral, _)
                | (Self::Hosted, crate::target::EntryContract::Hosted)
                | (Self::Freestanding | Self::Embedded, crate::target::EntryContract::Freestanding)
        )
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProfilesManifest {
    #[serde(default)]
    pub(crate) debug: ProfileManifest,
    #[serde(default)]
    pub(crate) release: ProfileManifest,
    #[serde(default)]
    pub(crate) size: ProfileManifest,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProfileManifest {
    pub(crate) opt_level: Option<OptimizationLevel>,
}

#[derive(Clone, Copy, Deserialize, Debug, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum OptimizationLevel {
    None,
    Speed,
    Size,
}

impl OptimizationLevel {
    /// The manifest spelling of the level.
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Speed => "speed",
            Self::Size => "size",
        }
    }
}

#[derive(Clone, Copy, Deserialize, Debug, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum BuildProfile {
    Debug,
    Release,
    Size,
}

impl BuildProfile {
    pub const fn directory_name(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Release => "release",
            Self::Size => "size",
        }
    }

    /// The profile a `--profile <name>` argument selects.
    pub fn from_name(name: &str) -> Result<Self, String> {
        match name {
            "debug" => Ok(Self::Debug),
            "release" => Ok(Self::Release),
            "size" => Ok(Self::Size),
            _ => Err(format!("unsupported build profile `{name}`")),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LibraryManifest {
    pub(crate) name: String,
    pub(crate) kind: LibraryKind,
}

#[derive(Clone, Copy, Deserialize, Debug, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum LibraryKind {
    Static,
    Shared,
}

pub(crate) fn read(path: &Path) -> Result<ActusManifest, ConfigurationError> {
    read_with_compiler_std(path, None)
}

pub(crate) fn read_with_compiler_std(
    path: &Path,
    compiler_std_manifest: Option<&Path>,
) -> Result<ActusManifest, ConfigurationError> {
    let source = std::fs::read_to_string(path).map_err(|error| {
        ConfigurationError::new(format!("cannot read `{}`: {error}", path.display()))
            .in_manifest(path)
    })?;
    let manifest = toml::from_str::<ActusManifest>(&source).map_err(|error| {
        // The parser's own message has no path and no code frame: the report
        // names the manifest and the place (ADR-0123, one diagnostic format).
        let message = error.message();
        let failure = if message.contains("unknown variant")
            && message.contains("core")
            && message.contains("std")
        {
            ConfigurationError::coded(
                crate::diagnostics::STRICT_RUNTIME_UNSUPPORTED,
                format!("unsupported runtime profile: {message}"),
            )
        } else {
            ConfigurationError::new(format!("cannot parse the manifest: {message}"))
        };
        let offset = error.span().map(|span| span.start);
        // The parser's message does not always name the key it is about.
        let key = offset.and_then(|offset| super::report::key_at(&source, offset));
        let failure = match key {
            Some(key) if !failure.message.contains(key.rsplit('.').next().unwrap_or(&key)) => {
                ConfigurationError { message: format!("{} in `{key}`", failure.message), ..failure }
            }
            _ => failure,
        };
        failure.at_offset(offset).in_manifest(path)
    })?;
    let is_compiler_std = compiler_std_manifest.is_some_and(|allowed| same_path(path, allowed))
        || is_compiler_owned_std_manifest(path, &manifest);
    validate(&manifest, is_compiler_std).map_err(|error| error.in_manifest(path))?;
    Ok(manifest)
}

fn same_path(left: &Path, right: &Path) -> bool {
    std::fs::canonicalize(left).ok() == std::fs::canonicalize(right).ok()
}

pub(crate) fn validate(
    manifest: &ActusManifest,
    allow_compiler_owned_std: bool,
) -> Result<(), ConfigurationError> {
    validate_package(manifest, allow_compiler_owned_std)?;
    validate_build(manifest)?;
    validate_libraries(manifest)?;
    validate_runtime_manifest(manifest)?;
    super::registries::validate_registries(&manifest.registries)?;
    super::dependency_source::dependency_sources(manifest).map(|_| ())
}

fn validate_package(
    manifest: &ActusManifest,
    allow_compiler_owned_std: bool,
) -> Result<(), ConfigurationError> {
    if manifest.package.name.trim().is_empty() || manifest.package.version.trim().is_empty() {
        let key = if manifest.package.name.trim().is_empty() {
            "package.name"
        } else {
            "package.version"
        };
        return Err(ConfigurationError::new(
            "Actus.toml package name and version must not be empty".to_owned(),
        )
        .at_key(key));
    }
    package_identity_name(&manifest.package.name, allow_compiler_owned_std)
        .map_err(|error| error.at_key("package.name"))?;
    if manifest.package.edition.as_deref().unwrap_or(DEFAULT_EDITION) != DEFAULT_EDITION {
        return Err(ConfigurationError::new(format!(
            "unsupported Actus edition; expected `{DEFAULT_EDITION}`"
        ))
        .at_key("package.edition"));
    }
    if manifest.package.entry.as_deref().is_some_and(|value| value.trim().is_empty()) {
        return Err(ConfigurationError::new("Actus.toml entry must not be empty".to_owned())
            .at_key("package.entry"));
    }
    validate_package_kind(manifest)?;
    validate_minimum_compiler(manifest)?;
    if manifest.package.source_root.as_deref().is_some_and(|value| value.trim().is_empty()) {
        return Err(ConfigurationError::new(
            "Actus.toml package.source_root must not be empty".to_owned(),
        )
        .at_key("package.source_root"));
    }
    Ok(())
}

/// A package whose `minimum_compiler` is newer than the running compiler is
/// refused: it needs a compiler this one is not (`E1800`, at the value). A
/// value that is not a version is reported where the manifest is published.
///
/// REQ-PKG-0069
fn validate_minimum_compiler(manifest: &ActusManifest) -> Result<(), ConfigurationError> {
    let Some(text) = manifest.package.minimum_compiler.as_deref() else { return Ok(()) };
    let (Ok(needed), Ok(running)) = (
        crate::package_identity::Version::parse(text),
        crate::package_identity::Version::parse(env!("CARGO_PKG_VERSION")),
    ) else {
        return Ok(());
    };
    if needed > running {
        return Err(ConfigurationError::new(format!(
            "the package `{}` needs actus >= {needed}; this is actus {running}",
            manifest.package.name
        ))
        .at_key("package.minimum_compiler"));
    }
    Ok(())
}

/// `kind` is `program` or `library`, and a library names no entry verb.
///
/// REQ-PKG-0059
fn validate_package_kind(manifest: &ActusManifest) -> Result<(), ConfigurationError> {
    let kind = super::types::PackageKind::from_manifest_value(manifest.package.kind.as_deref())
        .map_err(|error| error.at_key("package.kind"))?;
    if kind == super::types::PackageKind::Library && manifest.package.entry.is_some() {
        return Err(ConfigurationError::new(
            "a library has no entry verb: remove `entry` or remove `kind = \"library\"`".to_owned(),
        )
        .at_key("package.entry"));
    }
    Ok(())
}

pub(crate) fn package_identity_name(
    name: &str,
    allow_compiler_owned_std: bool,
) -> Result<String, ConfigurationError> {
    let identity = name.replace('-', "_");
    let mut characters = identity.chars();
    let valid_start = characters
        .next()
        .is_some_and(|character| character == '_' || character.is_ascii_alphabetic());
    let valid_rest =
        characters.all(|character| character == '_' || character.is_ascii_alphanumeric());
    if !valid_start || !valid_rest {
        return Err(ConfigurationError::coded(
            crate::diagnostics::STRICT_PACKAGE_IDENTITY_INVALID,
            format!("Actus.toml package name `{name}` is not a valid identity namespace"),
        ));
    }
    if identity == "builtin" || (identity == "std" && !allow_compiler_owned_std) {
        return Err(ConfigurationError::coded(
            crate::diagnostics::STRICT_PACKAGE_IDENTITY_INVALID,
            format!("Actus.toml package name `{name}` is reserved for compiler-owned declarations"),
        ));
    }
    Ok(identity)
}

pub(crate) fn is_compiler_owned_std_manifest(path: &Path, manifest: &ActusManifest) -> bool {
    // `./Actus.toml` has no parent directory name until it is made absolute.
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    manifest.package.name == "std"
        && matches!(
            manifest.runtime.as_ref().map(|runtime| runtime.kind),
            Some(RuntimePackageKind::Builtin)
        )
        && path.file_name().is_some_and(|name| name == MANIFEST_FILE_NAME)
        && path.parent().and_then(Path::file_name).is_some_and(|name| name == "std")
        && path
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .is_some_and(|name| name == "library")
}

fn validate_build(manifest: &ActusManifest) -> Result<(), ConfigurationError> {
    if manifest.build.linker.as_deref().is_some_and(|value| value.trim().is_empty()) {
        return Err(ConfigurationError::new("Actus.toml linker must not be empty".to_owned())
            .at_key("build.linker"));
    }
    if manifest.build.linker_script.as_deref().is_some_and(|value| value.trim().is_empty()) {
        return Err(ConfigurationError::new(
            "Actus.toml linker_script must not be empty".to_owned(),
        )
        .at_key("build.linker_script"));
    }
    if manifest.build.native_module.as_deref().is_some_and(|value| value.trim().is_empty()) {
        return Err(ConfigurationError::new(
            "Actus.toml native_module must not be empty".to_owned(),
        )
        .at_key("build.native_module"));
    }
    if manifest.build.library_paths.iter().any(|path| path.trim().is_empty()) {
        return Err(ConfigurationError::new(
            "Actus.toml library_paths must not contain empty paths".to_owned(),
        )
        .at_key("build.library_paths"));
    }
    Ok(())
}

fn validate_libraries(manifest: &ActusManifest) -> Result<(), ConfigurationError> {
    if let Some(library) = manifest
        .build
        .libraries
        .iter()
        .find(|library| library.name.trim().is_empty() || library.name.starts_with('-'))
    {
        return Err(ConfigurationError::new(format!(
            "Actus.toml library name `{}` must be non-empty and must not start with `-`",
            library.name
        )));
    }
    Ok(())
}

fn validate_runtime_manifest(manifest: &ActusManifest) -> Result<(), ConfigurationError> {
    let Some(runtime) = &manifest.runtime else { return Ok(()) };
    match runtime.kind {
        RuntimePackageKind::Builtin => {}
    }
    let mut names = std::collections::BTreeSet::new();
    for module in &runtime.modules {
        if module.name.trim().is_empty() || module.path.trim().is_empty() {
            return Err(ConfigurationError::new(
                "Actus.toml runtime modules require non-empty name and path".to_owned(),
            ));
        }
        if !names.insert(&module.name) {
            return Err(ConfigurationError::new(format!(
                "Actus.toml runtime module `{}` is declared more than once",
                module.name
            )));
        }
        if module.targets.is_empty() {
            return Err(ConfigurationError::new(format!(
                "Actus.toml runtime module `{}` must declare at least one target class",
                module.name
            )));
        }
    }
    Ok(())
}

pub(crate) fn source_root(manifest: &ActusManifest, directory: &Path) -> PathBuf {
    directory.join(manifest.package.source_root.as_deref().unwrap_or("src"))
}

pub(crate) fn find_manifest(start: &Path) -> Option<PathBuf> {
    start.ancestors().find_map(manifest_in_directory)
}

pub(crate) fn manifest_in_directory(directory: &Path) -> Option<PathBuf> {
    let canonical = directory.join(MANIFEST_FILE_NAME);
    canonical.is_file().then_some(canonical)
}

#[cfg(test)]
mod tests {
    use super::RuntimeTargetClass;
    use crate::target::EntryContract;

    #[test]
    fn runtime_target_classes_match_hosted_and_embedded_contracts() {
        assert!(RuntimeTargetClass::TargetNeutral.applies_to(EntryContract::Hosted));
        assert!(RuntimeTargetClass::TargetNeutral.applies_to(EntryContract::Freestanding));
        assert!(RuntimeTargetClass::Hosted.applies_to(EntryContract::Hosted));
        assert!(!RuntimeTargetClass::Hosted.applies_to(EntryContract::Freestanding));
        assert!(RuntimeTargetClass::Freestanding.applies_to(EntryContract::Freestanding));
        assert!(RuntimeTargetClass::Embedded.applies_to(EntryContract::Freestanding));
        assert!(!RuntimeTargetClass::Embedded.applies_to(EntryContract::Hosted));
    }
}
