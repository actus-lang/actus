//! The registry requirements of a manifest and of the local packages it
//! reaches (ADR-0139 rules R7 and R9).
//!
//! Resolution starts from these requirements. A local `path` package has no
//! registry version; its own registry dependencies join the graph, under the
//! chain of path packages that leads to it.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::ConfigurationError;
use super::constraint::VersionConstraint;
use super::dependency_source::{DependencySource, dependency_sources};
use super::manifest;
use super::package_name::PackageName;

/// One registry dependency of the root manifest or of a path package.
///
/// REQ-PKG-0019
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RootRequirement {
    /// The local names of the path packages between the root manifest and the
    /// manifest that declares the dependency; empty for the root manifest.
    pub via: Vec<String>,
    /// The key of the dependency in the manifest that declares it.
    pub local_name: String,
    pub package: PackageName,
    pub requirement: VersionConstraint,
    /// The base URL of the registry the package comes from.
    pub registry_url: String,
}

/// The registry dependencies of the manifest at `manifest_path` and, through
/// `path` dependencies, of every local package it reaches, in the order they
/// are found.
///
/// REQ-PKG-0019
pub fn registry_requirements(
    manifest_path: &Path,
) -> Result<Vec<RootRequirement>, ConfigurationError> {
    let mut requirements = Vec::new();
    let mut stack = HashSet::new();
    collect(manifest_path, &mut Vec::new(), &mut stack, &mut requirements)?;
    Ok(requirements)
}

fn collect(
    manifest_path: &Path,
    via: &mut Vec<String>,
    stack: &mut HashSet<PathBuf>,
    requirements: &mut Vec<RootRequirement>,
) -> Result<(), ConfigurationError> {
    let canonical = fs::canonicalize(manifest_path).map_err(|error| {
        ConfigurationError::new(format!(
            "cannot resolve manifest `{}`: {error}",
            manifest_path.display()
        ))
    })?;
    if !stack.insert(canonical.clone()) {
        return Err(ConfigurationError::new(format!(
            "DependencyCycle: dependency graph contains `{}`",
            canonical.display()
        )));
    }
    let parsed = manifest::read(&canonical)?;
    for (local_name, source) in dependency_sources(&parsed)? {
        match source {
            DependencySource::Registry(dependency) => requirements.push(RootRequirement {
                via: via.clone(),
                local_name,
                package: dependency.package,
                requirement: dependency.requirement,
                registry_url: dependency.registry_url,
            }),
            DependencySource::Path { path, .. } => {
                let directory = canonical.parent().unwrap_or_else(|| Path::new(".")).join(path);
                let Some(child) = manifest::manifest_in_directory(&directory) else { continue };
                via.push(local_name);
                collect(&child, via, stack, requirements)?;
                via.pop();
            }
        }
    }
    stack.remove(&canonical);
    Ok(())
}
