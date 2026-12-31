use std::fs;
use std::path::{Path, PathBuf};

use super::error::PublishError;
use crate::packages::identity::{PackageName, Version};
use crate::packages::registry::RegistryConfig;

/// The files of a publication, relative to the output directory.
pub(super) struct OutputFiles {
    pub(super) index: PathBuf,
    pub(super) owner_names: PathBuf,
    pub(super) archive: PathBuf,
    pub(super) provenance: PathBuf,
}

/// What is written into the output directory.
pub(super) struct Publication<'a> {
    pub(super) out: &'a Path,
    pub(super) package: &'a PackageName,
    pub(super) version: &'a Version,
    pub(super) base_url: &'a str,
    pub(super) config: &'a RegistryConfig,
    /// The text of the index file before this publication.
    pub(super) index_text: &'a str,
    /// The names of the owner before this publication.
    pub(super) owner_names: &'a [String],
    /// The new index line.
    pub(super) line: &'a str,
    /// The archive that was built.
    pub(super) archive: &'a Path,
    /// The provenance record, one line of JSON.
    pub(super) provenance: &'a str,
}

/// Writes the directory that becomes the pull request: `index/<owner>/<name>`
/// with the existing lines and the new one, `owners/<owner>` with the name of
/// the package, the archive at the path the registry's `dl` template names, and
/// `provenance/<owner>/<name>/<version>.json`.
///
/// REQ-PKG-0051, REQ-PKG-0077
pub(super) fn write_output(publication: &Publication<'_>) -> Result<OutputFiles, PublishError> {
    let Publication { out, package, version, base_url, config, .. } = *publication;
    let files = OutputFiles {
        index: PathBuf::from("index").join(package.owner()).join(package.name()),
        owner_names: PathBuf::from("owners").join(package.owner()),
        archive: archive_path(base_url, &config.archive_url(package, version), package, version),
        provenance: PathBuf::from("provenance")
            .join(package.owner())
            .join(package.name())
            .join(format!("{version}.json")),
    };
    let mut index = publication.index_text.to_owned();
    if !index.is_empty() && !index.ends_with('\n') {
        index.push('\n');
    }
    index.push_str(publication.line);
    index.push('\n');
    let mut names = publication.owner_names.to_vec();
    if !names.iter().any(|name| name == package.name()) {
        names.push(package.name().to_owned());
    }
    let names = names.iter().map(|name| format!("{name}\n")).collect::<String>();
    write_file(&out.join(&files.index), index.as_bytes())?;
    write_file(&out.join(&files.owner_names), names.as_bytes())?;
    let bytes = fs::read(publication.archive).map_err(|error| {
        PublishError::new("output", format!("cannot read the archive: {error}"))
    })?;
    write_file(&out.join(&files.archive), &bytes)?;
    write_file(&out.join(&files.provenance), publication.provenance.as_bytes())?;
    Ok(files)
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), PublishError> {
    let refuse = |error: std::io::Error| {
        PublishError::new("output", format!("cannot write `{}`: {error}", path.display()))
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(refuse)?;
    }
    fs::write(path, bytes).map_err(refuse)
}

/// The path of the archive in the registry's storage: the path of its download
/// URL below the registry's base URL when the URL is below it, otherwise the
/// path of the URL itself.
///
/// REQ-PKG-0051
fn archive_path(
    base_url: &str,
    archive_url: &str,
    package: &PackageName,
    version: &Version,
) -> PathBuf {
    let base = base_url.trim_end_matches('/');
    let relative = archive_url
        .strip_prefix(base)
        .and_then(|rest| rest.strip_prefix('/'))
        .map(str::to_owned)
        .or_else(|| {
            let without_scheme = archive_url.split_once("://").map(|(_, rest)| rest)?;
            let path = without_scheme.split_once('/').map_or("", |(_, path)| path);
            Some(path.to_owned())
        })
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| format!("{}/{}/{version}.tar", package.owner(), package.name()));
    relative.split('/').filter(|part| !part.is_empty() && *part != "..").collect()
}
