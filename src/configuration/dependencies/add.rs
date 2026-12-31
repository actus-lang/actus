//! `actus add` (ADR-0139 rule R8): a registry dependency is added to
//! `Actus.toml` as a visible change, and the lockfile is resolved.

use std::fs;
use std::path::Path;

use crate::configuration::lockfile::LockfileError;
use crate::configuration::lockfile::{LockReport, sync_resolved_lock_with_report};
use crate::configuration::manifest;
use crate::configuration::manifest::add_dependency_line;
use crate::configuration::manifest::registry_base_url;
use crate::packages::identity::{PackageName, VersionConstraint, is_module_name};
use crate::packages::registry::IndexSource;

/// What `actus add` was asked to add.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AddRequest {
    pub package: String,
    /// The requirement, or `None` for `^<newest published version>`.
    pub requirement: Option<String>,
    /// The local name, or `None` for the name of the package.
    pub local_name: Option<String>,
    /// A name of `[registries]`, or `None` for the default registry.
    pub registry: Option<String>,
}

/// What `actus add` wrote.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AddReport {
    /// The line added to the `[dependencies]` table.
    pub line: String,
    pub lock: LockReport,
}

/// Adds the dependency to the manifest at `manifest` and writes the lockfile.
/// The requirement defaults to `^` and the newest version that is published
/// and not yanked. A local name that the manifest already uses is an error.
/// When the lockfile cannot be resolved, the manifest is written back as it
/// was.
///
/// REQ-PKG-0042
pub fn add_dependency(
    manifest: &Path,
    request: &AddRequest,
    source: &dyn IndexSource,
) -> Result<AddReport, LockfileError> {
    let on_manifest = |message: String| LockfileError::on_manifest(message, manifest);
    let package = PackageName::parse(&request.package).map_err(&on_manifest)?;
    let local_name = request.local_name.clone().unwrap_or_else(|| package.name().to_owned());
    if !is_module_name(&local_name) {
        return Err(on_manifest(format!(
            "`{local_name}` is not a valid module name for a dependency"
        )));
    }
    let original = fs::read_to_string(manifest)
        .map_err(|error| on_manifest(format!("cannot read the manifest: {error}")))?;
    let parsed = manifest::read(manifest).map_err(|error| on_manifest(error.to_string()))?;
    let registry_url =
        registry_base_url(&parsed.registries, request.registry.as_deref()).map_err(&on_manifest)?;
    let requirement = match &request.requirement {
        Some(text) => {
            VersionConstraint::parse(text)
                .map_err(|error| on_manifest(format!("invalid requirement `{text}`: {error}")))?;
            text.clone()
        }
        None => newest_requirement(source, &registry_url, &package).map_err(&on_manifest)?,
    };
    let registry = request
        .registry
        .as_ref()
        .map(|name| format!(", registry = \"{name}\""))
        .unwrap_or_default();
    let line = format!(
        "{local_name} = {{ package = \"{package}\", version = \"{requirement}\"{registry} }}"
    );
    let text = add_dependency_line(&original, &local_name, &line)
        .map_err(|error| on_manifest(error.to_string()))?;
    fs::write(manifest, &text)
        .map_err(|error| on_manifest(format!("cannot write the manifest: {error}")))?;
    match sync_resolved_lock_with_report(manifest, source) {
        Ok(lock) => Ok(AddReport { line, lock }),
        Err(error) => {
            let _ = fs::write(manifest, original);
            Err(error)
        }
    }
}

/// `^` and the newest published version of `package` that is not yanked and
/// not a pre-release.
fn newest_requirement(
    source: &dyn IndexSource,
    registry_url: &str,
    package: &PackageName,
) -> Result<String, String> {
    let entries = source.versions(registry_url, package).map_err(|error| error.to_string())?;
    entries
        .iter()
        .filter(|entry| !entry.yanked && !entry.version.is_pre_release())
        .map(|entry| &entry.version)
        .max()
        .map(|newest| format!("^{newest}"))
        .ok_or_else(|| format!("`{package}` has no published version that is not yanked"))
}
