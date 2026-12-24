use std::fs;
use std::path::{Path, PathBuf};

use super::compatibility::check_interface;
use super::error::PublishError;
use super::gates::{GateRunner, run_gates};
use super::index_line::index_line;
use super::index_state::read_existing;
use super::output::{Publication, write_output};
use super::rules::{check_look_alike, check_manifest, check_version_is_new};
use super::source::{Source, read_source};
use super::version_interfaces::published_version_interface;
use crate::configuration::publishable_manifest;
use crate::packages::archive::create_package_archive;
use crate::packages::identity::{PackageName, Version};
use crate::packages::registry::RegistryContext;
use crate::scratch::ScratchDirectory;

/// What a publication is asked to do.
#[derive(Clone, Debug)]
pub struct PublishRequest<'a> {
    /// The manifest of the package.
    pub manifest: &'a Path,
    /// The full name `<owner>/<name>` the package is published under.
    pub package: &'a str,
    /// The base URL of the registry whose index the new line is for.
    pub registry_url: &'a str,
    /// The directory the pull request is written to.
    pub out: &'a Path,
    /// The compiler that publishes; its version is the minimum compiler of
    /// the new version unless the manifest names one.
    pub compiler: &'a Version,
    /// Only a registry that is a directory is read.
    pub offline: bool,
    /// Where the earlier version is cached, for the interface check.
    pub context: &'a RegistryContext,
}

/// What a publication wrote.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishReport {
    pub package: String,
    pub version: String,
    /// The `sha256` of the archive.
    pub checksum: String,
    pub interface_hash: String,
    /// The index line that was added.
    pub index_line: String,
    pub out: PathBuf,
    /// The files written, relative to `out`.
    pub index: PathBuf,
    pub owner_names: PathBuf,
    pub archive: PathBuf,
    /// The provenance record (ADR-0142 rule O9).
    pub provenance: PathBuf,
}

/// Checks the package against the rules of the registry and writes the
/// directory that becomes the pull request. Each gate that fails stops the
/// publication with its reason; nothing is written before the last one passes.
///
/// The gates, in order: the name, the manifest (no local package, no git
/// source) and the version, which is not published yet; the look-alike rule on
/// the names of the owner; `check --strict` and `test --strict`; the interface
/// compared with the highest earlier version of the same major.
///
/// REQ-PKG-0051, REQ-PKG-0052, REQ-PKG-0055, REQ-PKG-0057, REQ-PKG-0058, REQ-PKG-0062
pub fn publish_package(
    request: &PublishRequest<'_>,
    gates: &dyn GateRunner,
) -> Result<PublishReport, PublishError> {
    let package = PackageName::parse(request.package)
        .map_err(|problem| PublishError::new("package name", problem))?;
    let manifest = publishable_manifest(request.manifest)
        .map_err(|error| PublishError::new("manifest", error.to_string()))?;
    check_manifest(&manifest, &package)?;
    let project = request.manifest.parent().unwrap_or_else(|| Path::new("."));
    let source = read_source(project)?;
    let existing = read_existing(request.registry_url, &package, request.offline)?;
    check_version_is_new(&existing.entries, &package, &manifest.version)?;
    check_look_alike(&existing.owner_names, &package)?;
    refuse_output_inside(project, request.out)?;
    run_gates(gates, project)?;
    let interface = published_version_interface(request.manifest, request.context)?;
    check_interface(
        &existing,
        &package,
        &manifest.version,
        request.registry_url,
        &interface,
        request.context,
    )?;
    let scratch = ScratchDirectory::new("actus-publish")
        .map_err(|error| PublishError::new("archive", error.to_string()))?;
    let archive = scratch.join("package.actus");
    build_and_write(request, &package, &manifest, &existing, &interface, &archive, &source)
}

fn build_and_write(
    request: &PublishRequest<'_>,
    package: &PackageName,
    manifest: &crate::configuration::PublishableManifest,
    existing: &super::index_state::ExistingIndex,
    interface: &crate::packages::interface::PackageInterface,
    scratch: &Path,
    source: &Source,
) -> Result<PublishReport, PublishError> {
    let project = request.manifest.parent().unwrap_or_else(|| Path::new("."));
    let archive = create_package_archive(project, scratch)
        .map_err(|error| PublishError::new("archive", error.to_string()))?;
    let line = index_line(package, manifest, request.compiler, &archive.checksum, interface);
    let files = write_output(&Publication {
        out: request.out,
        package,
        version: &manifest.version,
        base_url: request.registry_url,
        config: &existing.config,
        index_text: &existing.index_text,
        owner_names: &existing.owner_names,
        line: &line,
        archive: scratch,
        provenance: &provenance_record(source, manifest),
    })?;
    Ok(PublishReport {
        package: package.to_string(),
        version: manifest.version.to_string(),
        checksum: archive.checksum,
        interface_hash: interface.hash(),
        index_line: line,
        out: request.out.to_owned(),
        index: files.index,
        owner_names: files.owner_names,
        archive: files.archive,
        provenance: files.provenance,
    })
}

/// The provenance record of a publication: one JSON object with the keys
/// `commit`, `directory`, `repository` and `tag` in this order, and a newline.
/// The tag is `v<version>` at the root of the repository and
/// `<directory>/v<version>` below it.
///
/// REQ-PKG-0077
fn provenance_record(
    source: &Source,
    manifest: &crate::configuration::PublishableManifest,
) -> String {
    let tag = if source.directory.is_empty() {
        format!("v{}", manifest.version)
    } else {
        format!("{}/v{}", source.directory, manifest.version)
    };
    let repository = manifest.repository.as_deref().unwrap_or_default();
    let record = serde_json::json!({
        "commit": source.commit,
        "directory": source.directory,
        "repository": repository,
        "tag": tag,
    });
    format!("{record}\n")
}

/// The output directory may not be inside the package, where its files would
/// become part of the next archive; the `target` directory is not archived and
/// is allowed. The output is compared as the file system names it: its nearest
/// existing ancestor is resolved, so a symlinked spelling of the package (as the
/// temporary directory of macOS is) is refused the same (BUG-0196).
///
/// REQ-PKG-0057
fn refuse_output_inside(project: &Path, out: &Path) -> Result<(), PublishError> {
    let project = fs::canonicalize(project).unwrap_or_else(|_| project.to_owned());
    let mut absolute = out.to_owned();
    if absolute.is_relative() {
        absolute = std::env::current_dir().unwrap_or_default().join(absolute);
    }
    let absolute = canonical_with_missing_tail(&absolute);
    let Ok(below) = absolute.strip_prefix(&project) else { return Ok(()) };
    if below.components().next().is_some_and(|first| first.as_os_str() == "target") {
        return Ok(());
    }
    Err(PublishError::new(
        "output",
        format!(
            "`--out {}` is inside the package, so its files would be archived; choose a directory outside it or below `target`",
            out.display()
        ),
    ))
}

/// `path` with its nearest existing ancestor resolved to the real directory and the
/// part that does not exist yet appended unchanged.
///
/// REQ-PKG-0057
fn canonical_with_missing_tail(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut existing = path;
    loop {
        if let Ok(real) = fs::canonicalize(existing) {
            return missing.iter().rev().fold(real, |resolved, part| resolved.join(part));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                existing = parent;
            }
            _ => return path.to_owned(),
        }
    }
}
