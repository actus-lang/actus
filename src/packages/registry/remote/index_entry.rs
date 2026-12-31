use serde::Deserialize;

use crate::ast::Effect;
use crate::packages::identity::{
    PackageName, RuntimeProfile, Version, VersionConstraint, is_module_name,
};
use crate::packages::integrity::is_sha256_checksum;

/// One version of a package: one line of its index file.
///
/// REQ-PKG-0014
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IndexEntry {
    pub package: PackageName,
    pub version: Version,
    /// The checksum of the archive, `sha256:<64 hex digits>`.
    pub checksum: String,
    pub dependencies: Vec<IndexDependency>,
    /// The lowest compiler version that builds the package.
    pub compiler: Version,
    pub runtime: RuntimeProfile,
    /// The effects of the public interface; empty until publishing computes
    /// them.
    pub effects: Vec<Effect>,
    /// The hash of the public interface, `sha256:<64 hex digits>`; absent until
    /// publishing computes it.
    pub interface_hash: Option<String>,
    pub yanked: bool,
}

/// A dependency of a published version, as its manifest declared it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IndexDependency {
    /// The local name, the key of the dependency in the manifest.
    pub local_name: String,
    pub package: PackageName,
    pub requirement: VersionConstraint,
    /// The base URL of the registry the package comes from; `None` for the
    /// default registry.
    pub registry: Option<String>,
}

#[derive(Deserialize)]
struct RawEntry {
    name: String,
    version: String,
    sha256: String,
    #[serde(default)]
    dependencies: Vec<RawDependency>,
    compiler: String,
    runtime: RuntimeProfile,
    #[serde(default)]
    effects: Vec<String>,
    #[serde(default)]
    interface: Option<String>,
    #[serde(default)]
    yanked: bool,
}

#[derive(Deserialize)]
struct RawDependency {
    name: String,
    package: String,
    requirement: String,
    #[serde(default)]
    registry: Option<String>,
}

impl IndexEntry {
    /// Reads one line of an index file. The fields `name`, `version`,
    /// `sha256`, `compiler` and `runtime` are required; `dependencies`,
    /// `effects`, `interface` and `yanked` default to none, none, absent and
    /// false. Fields this compiler does not know are ignored, so the index can
    /// grow; the optional `description` (ADR-0144) is one of them: a line with
    /// it and a line without it are both valid.
    ///
    /// REQ-PKG-0014, REQ-PKG-0015, REQ-PKG-0083
    pub(super) fn parse(line: &str) -> Result<Self, String> {
        let raw: RawEntry = serde_json::from_str(line).map_err(|error| error.to_string())?;
        let package = PackageName::parse(&raw.name)?;
        let version = Version::parse(&raw.version)
            .map_err(|error| format!("invalid version `{}`: {error}", raw.version))?;
        check_checksum("sha256", &raw.sha256)?;
        if let Some(hash) = &raw.interface {
            check_checksum("interface", hash)?;
        }
        let compiler = Version::parse(&raw.compiler)
            .map_err(|error| format!("invalid compiler version `{}`: {error}", raw.compiler))?;
        let effects = raw
            .effects
            .iter()
            .map(|name| Effect::parse(name).ok_or_else(|| format!("unknown effect `{name}`")))
            .collect::<Result<_, _>>()?;
        let dependencies =
            raw.dependencies.into_iter().map(IndexDependency::parse).collect::<Result<_, _>>()?;
        Ok(Self {
            package,
            version,
            checksum: raw.sha256,
            dependencies,
            compiler,
            runtime: raw.runtime,
            effects,
            interface_hash: raw.interface,
            yanked: raw.yanked,
        })
    }
}

impl IndexDependency {
    fn parse(raw: RawDependency) -> Result<Self, String> {
        if !is_module_name(&raw.name) {
            return Err(format!("dependency `{}` is not a valid module name", raw.name));
        }
        let package = PackageName::parse(&raw.package)
            .map_err(|problem| format!("dependency `{}`: {problem}", raw.name))?;
        let requirement = VersionConstraint::parse(&raw.requirement).map_err(|error| {
            format!("dependency `{}`: invalid requirement `{}`: {error}", raw.name, raw.requirement)
        })?;
        if let Some(registry) = &raw.registry
            && !(registry.starts_with("https://") || registry.starts_with("file://"))
        {
            return Err(format!(
                "dependency `{}`: the registry `{registry}` is not an `https://` or `file://` base URL",
                raw.name
            ));
        }
        Ok(Self { local_name: raw.name, package, requirement, registry: raw.registry })
    }
}

fn check_checksum(field: &str, text: &str) -> Result<(), String> {
    if is_sha256_checksum(text) {
        return Ok(());
    }
    Err(format!("`{field}` is `{text}`, which is not of the form `sha256:<64 hex digits>`"))
}
