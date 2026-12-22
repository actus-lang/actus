use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::configuration::ConfigurationError;
use crate::configuration::checksum::content_checksum;
use crate::configuration::manifest::{ActusManifest, source_root};
use crate::configuration::manifest::{DependencySource, RegistryDependency, dependency_sources};

#[derive(Clone, Debug)]
pub(crate) struct DependencyPackage {
    pub(crate) identity_name: String,
    pub(crate) source_root: Option<PathBuf>,
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) path: Option<String>,
    pub(crate) checksum: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct DependencyGraph {
    pub(crate) roots: BTreeMap<String, PathBuf>,
    /// The canonical package of each local name: `<owner>/<name>` of a
    /// registry package, the manifest name of a path package. Native symbols
    /// name a package by it and never by the local name (REQ-CG-0018).
    pub(crate) canonical_packages: BTreeMap<String, String>,
    pub(crate) packages: Vec<DependencyPackage>,
}

pub(crate) fn resolve(manifest_path: &Path) -> Result<DependencyGraph, ConfigurationError> {
    let mut graph = DependencyGraph::default();
    let mut visiting = BTreeSet::new();
    let compiler_std_manifest =
        crate::configuration::resolution::compiler_owned_std_canonical_root()
            .and_then(|source_root| source_root.parent().map(|package| package.join("Actus.toml")));
    visit_manifest(manifest_path, &mut graph, &mut visiting, compiler_std_manifest.as_deref())?;
    graph.packages.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(graph)
}

fn visit_manifest(
    manifest_path: &Path,
    graph: &mut DependencyGraph,
    visiting: &mut BTreeSet<PathBuf>,
    compiler_std_manifest: Option<&Path>,
) -> Result<(), ConfigurationError> {
    let canonical = canonical_manifest_path(manifest_path)?;
    if !visiting.insert(canonical.clone()) {
        return Err(ConfigurationError::new(format!(
            "DependencyCycle: dependency graph contains `{}`",
            canonical.display()
        )));
    }
    let manifest =
        crate::configuration::manifest::read_with_compiler_std(&canonical, compiler_std_manifest)?;
    let dependencies = dependency_sources(&manifest)?;
    visit_dependency_sources(&canonical, dependencies, graph, visiting, compiler_std_manifest)?;
    visiting.remove(&canonical);
    Ok(())
}

fn canonical_manifest_path(manifest_path: &Path) -> Result<PathBuf, ConfigurationError> {
    fs::canonicalize(manifest_path).map_err(|error| {
        ConfigurationError::new(format!(
            "cannot resolve manifest `{}`: {error}",
            manifest_path.display()
        ))
    })
}

fn visit_dependency_sources(
    canonical: &Path,
    dependencies: BTreeMap<String, DependencySource>,
    graph: &mut DependencyGraph,
    visiting: &mut BTreeSet<PathBuf>,
    compiler_std_manifest: Option<&Path>,
) -> Result<(), ConfigurationError> {
    for (name, source) in dependencies {
        match source {
            DependencySource::Registry(registry) => record_registry_package(graph, name, registry)?,
            DependencySource::Path { path, version } => visit_local_dependency(
                canonical,
                name,
                path,
                version,
                graph,
                visiting,
                compiler_std_manifest,
            )?,
        }
    }
    Ok(())
}

/// A registry dependency is recorded under its local name with the
/// requirement as written; it has no source root until it is fetched.
fn record_registry_package(
    graph: &mut DependencyGraph,
    name: String,
    registry: RegistryDependency,
) -> Result<(), ConfigurationError> {
    record_package(
        graph,
        DependencyPackage {
            identity_name: name.clone(),
            source_root: None,
            name,
            version: registry.requirement_text,
            path: None,
            checksum: None,
        },
    )
}

fn visit_local_dependency(
    parent_manifest: &Path,
    name: String,
    relative_path: String,
    version: Option<String>,
    graph: &mut DependencyGraph,
    visiting: &mut BTreeSet<PathBuf>,
    compiler_std_manifest: Option<&Path>,
) -> Result<(), ConfigurationError> {
    let (package_root, dependency_manifest, child) =
        load_local_dependency(parent_manifest, &name, &relative_path, compiler_std_manifest)?;
    super::path_checks::reject_compiler_owned_std(
        &name,
        &relative_path,
        &dependency_manifest,
        compiler_std_manifest,
    )?;
    super::path_checks::require_library(&name, &relative_path, &child, &package_root)?;
    validate_dependency_version(&name, version.as_deref(), &child.package.version)?;
    let child_source_root = dependency_source_root(&name, &child, &package_root)?;
    graph.roots.insert(name.clone(), child_source_root.clone());
    graph.canonical_packages.insert(name.clone(), child.package.name.clone());
    record_local_package(graph, name, relative_path, child_source_root, &child, &package_root)?;
    visit_manifest(&dependency_manifest, graph, visiting, compiler_std_manifest)
}

fn dependency_source_root(
    name: &str,
    child: &ActusManifest,
    package_root: &Path,
) -> Result<PathBuf, ConfigurationError> {
    let child_source_root = source_root(child, package_root);
    if child_source_root.is_dir() {
        return Ok(child_source_root);
    }
    Err(ConfigurationError::new(format!(
        "InvalidSourceRoot: dependency `{name}` source root `{}` does not exist",
        child_source_root.display()
    )))
}

fn record_local_package(
    graph: &mut DependencyGraph,
    name: String,
    relative_path: String,
    source_root: PathBuf,
    child: &ActusManifest,
    package_root: &Path,
) -> Result<(), ConfigurationError> {
    record_package(
        graph,
        DependencyPackage {
            identity_name: child.package.name.clone(),
            source_root: fs::canonicalize(source_root).ok(),
            name,
            version: child.package.version.clone(),
            path: Some(relative_path),
            checksum: Some(content_checksum(package_root)?),
        },
    )
}

fn load_local_dependency(
    parent_manifest: &Path,
    name: &str,
    relative_path: &str,
    compiler_std_manifest: Option<&Path>,
) -> Result<(PathBuf, PathBuf, ActusManifest), ConfigurationError> {
    let package_root =
        parent_manifest.parent().unwrap_or_else(|| Path::new(".")).join(relative_path);
    let Some(dependency_manifest) =
        crate::configuration::manifest::manifest_in_directory(&package_root)
    else {
        return Err(ConfigurationError::new(format!(
            "InvalidDependencyPath: dependency `{name}` has no Actus.toml at `{}`",
            package_root.display()
        )));
    };
    let child = crate::configuration::manifest::read_with_compiler_std(
        &dependency_manifest,
        compiler_std_manifest,
    )?;
    Ok((package_root, dependency_manifest, child))
}

fn validate_dependency_version(
    name: &str,
    constraint_text_value: Option<&str>,
    package_version_text: &str,
) -> Result<(), ConfigurationError> {
    let Some(constraint_text_value) = constraint_text_value else {
        return Ok(());
    };
    let constraint = crate::packages::identity::VersionConstraint::parse(constraint_text_value)
        .map_err(|error| {
            ConfigurationError::new(format!("InvalidVersionConstraint for `{name}`: {error}"))
        })?;
    let package_version =
        crate::packages::identity::Version::parse(package_version_text).map_err(|error| {
            ConfigurationError::new(format!("InvalidVersion for `{name}`: {error}"))
        })?;
    if constraint.matches(&package_version) {
        return Ok(());
    }
    Err(ConfigurationError::new(format!(
        "VersionConflict: dependency `{name}` requires `{}` but package provides `{package_version_text}`",
        constraint
    )))
}

fn record_package(
    graph: &mut DependencyGraph,
    package: DependencyPackage,
) -> Result<(), ConfigurationError> {
    if let Some(previous) = graph.packages.iter().find(|entry| entry.name == package.name) {
        if previous.version != package.version || previous.path != package.path {
            return Err(ConfigurationError::new(format!(
                "VersionConflict: dependency `{}` resolves to incompatible packages",
                package.name
            )));
        }
        return Ok(());
    }
    graph.packages.push(package);
    Ok(())
}
