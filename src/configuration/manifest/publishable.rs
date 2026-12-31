//! What `actus publish` reads from a manifest (ADR-0139 rules R3, R11 and R17).

use std::fs;
use std::path::{Path, PathBuf};

use super::dependency_source::{DependencySource, dependency_sources};
use crate::configuration::ConfigurationError;
use crate::configuration::manifest;
use crate::packages::identity::{RuntimeProfile, Version};
use crate::packages::registry::DEFAULT_REGISTRY_URL;

/// A registry dependency of a package, as an index line records it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishedDependency {
    /// The key of the dependency in the manifest, the local name.
    pub local_name: String,
    pub package: String,
    /// The requirement as written.
    pub requirement: String,
    /// The base URL of its registry, or `None` for the default registry.
    pub registry: Option<String>,
}

/// The parts of a manifest that a published version is made of.
#[derive(Clone, Debug)]
pub struct PublishableManifest {
    pub name: String,
    pub version: Version,
    pub runtime: RuntimeProfile,
    pub dependencies: Vec<PublishedDependency>,
    /// The local names of the dependencies that are local packages (`path`).
    pub path_dependencies: Vec<String>,
    /// The `minimum_compiler` of the manifest, when it names one.
    pub minimum_compiler: Option<Version>,
    /// The `repository` of the manifest, when it names one (ADR-0142 rule O8).
    pub repository: Option<String>,
    /// The `description` of the manifest, when it has one (ADR-0144 rule S1).
    pub description: Option<String>,
    /// The source root of the package.
    pub source_root: PathBuf,
    /// Whether the package is a program or a library (`entry`).
    pub kind: crate::configuration::PackageKind,
    /// The registries the manifest names, by name.
    pub registries: std::collections::BTreeMap<String, String>,
}

/// Reads the manifest at `path` for publishing. A dependency on a git source
/// is refused here, whatever form it has: a published package stands on
/// immutable archives only.
///
/// REQ-PKG-0053
pub fn publishable_manifest(path: &Path) -> Result<PublishableManifest, ConfigurationError> {
    refuse_git_dependencies(path)?;
    let manifest = manifest::read(path)?;
    let sources = dependency_sources(&manifest)?;
    let mut dependencies = Vec::new();
    let mut path_dependencies = Vec::new();
    for (local_name, source) in sources {
        match source {
            DependencySource::Path { .. } => path_dependencies.push(local_name),
            DependencySource::Registry(dependency) => dependencies.push(PublishedDependency {
                local_name,
                package: dependency.package.to_string(),
                requirement: dependency.requirement_text,
                registry: Some(dependency.registry_url)
                    .filter(|url| url.as_str() != DEFAULT_REGISTRY_URL),
            }),
        }
    }
    let version = Version::parse(&manifest.package.version).map_err(|error| {
        ConfigurationError::new(format!("the package version is not a version: {error}"))
    })?;
    let minimum_compiler =
        manifest.package.minimum_compiler.as_deref().map(Version::parse).transpose().map_err(
            |error| {
                ConfigurationError::new(format!("`minimum_compiler` is not a version: {error}"))
            },
        )?;
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    Ok(PublishableManifest {
        name: manifest.package.name.clone(),
        version,
        runtime: manifest.build.runtime.unwrap_or_default(),
        dependencies,
        path_dependencies,
        minimum_compiler,
        repository: manifest.package.repository.clone(),
        description: manifest.package.description.clone(),
        source_root: manifest::source_root(&manifest, directory),
        kind: crate::configuration::PackageKind::from_manifest_value(
            manifest.package.kind.as_deref(),
        )?,
        registries: manifest.registries.clone(),
    })
}

/// A dependency table with a `git` key is refused with the rule of ADR-0139
/// [R17] before the manifest is read as a whole.
fn refuse_git_dependencies(path: &Path) -> Result<(), ConfigurationError> {
    let text = fs::read_to_string(path).map_err(|error| {
        ConfigurationError::new(format!("cannot read `{}`: {error}", path.display()))
    })?;
    let Ok(document) = toml::from_str::<toml::Table>(&text) else { return Ok(()) };
    let Some(dependencies) = document.get("dependencies").and_then(toml::Value::as_table) else {
        return Ok(());
    };
    for (name, dependency) in dependencies {
        if dependency.as_table().is_some_and(|table| table.contains_key("git")) {
            return Err(ConfigurationError::new(format!(
                "dependency `{name}` is a git source, and a published package depends on registry packages only"
            )));
        }
    }
    Ok(())
}
