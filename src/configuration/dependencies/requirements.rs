//! The registry requirements of a manifest and of the local packages it
//! reaches (ADR-0139 rules R7 and R9).
//!
//! Resolution starts from these requirements. A local `path` package has no
//! registry version; its own registry dependencies join the graph, under the
//! chain of path packages that leads to it.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::configuration::ConfigurationError;
use crate::configuration::manifest;
use crate::configuration::manifest::{DependencySource, dependency_sources};
use crate::packages::registry::{AllowedEffects, RootRequirement};

/// The registry dependencies of the manifest at `manifest_path` and, through
/// `path` dependencies, of every local package it reaches, in the order they
/// are found.
///
/// REQ-PKG-0019
pub fn registry_requirements(
    manifest_path: &Path,
) -> Result<Vec<RootRequirement>, ConfigurationError> {
    registry_requirements_with_effects(manifest_path).map(|(requirements, _)| requirements)
}

/// [`registry_requirements`] and the effects each dependency allows (`effects`
/// of the dependency table; a dependency without the key allows every effect).
///
/// REQ-EFF-0002
pub fn registry_requirements_with_effects(
    manifest_path: &Path,
) -> Result<(Vec<RootRequirement>, AllowedEffects), ConfigurationError> {
    let mut requirements = Vec::new();
    let mut allowed = AllowedEffects::none();
    let mut stack = BTreeSet::new();
    let mut walk = Walk { requirements: &mut requirements, allowed: &mut allowed };
    collect(manifest_path, &mut Vec::new(), &mut stack, &mut walk)?;
    Ok((requirements, allowed))
}

/// What the walk over the manifests collects.
struct Walk<'a> {
    requirements: &'a mut Vec<RootRequirement>,
    allowed: &'a mut AllowedEffects,
}

fn collect(
    manifest_path: &Path,
    via: &mut Vec<String>,
    stack: &mut BTreeSet<PathBuf>,
    walk: &mut Walk<'_>,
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
            DependencySource::Registry(dependency) => {
                if dependency.has_effect_list {
                    walk.allowed.allow(via.clone(), local_name.clone(), dependency.effects);
                }
                walk.requirements.push(RootRequirement {
                    via: via.clone(),
                    local_name,
                    package: dependency.package,
                    requirement: dependency.requirement,
                    registry_url: dependency.registry_url,
                });
            }
            DependencySource::Path { path, .. } => {
                let directory = canonical.parent().unwrap_or_else(|| Path::new(".")).join(path);
                let Some(child) = manifest::manifest_in_directory(&directory) else { continue };
                via.push(local_name);
                collect(&child, via, stack, walk)?;
                via.pop();
            }
        }
    }
    stack.remove(&canonical);
    Ok(())
}
