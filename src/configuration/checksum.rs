use std::fs;
use std::path::{Path, PathBuf};

use super::ConfigurationError;
use crate::packages::integrity::{ChecksumHasher, sha256_checksum};

/// The sha256 checksum of the files of a package directory, in sorted order.
///
/// REQ-PKG-0001
pub(crate) fn content_checksum(root: &Path) -> Result<String, ConfigurationError> {
    let mut files = Vec::new();
    collect_files(root, root, &mut files)?;
    files.sort_by(|left, right| left.0.cmp(&right.0));
    let mut hasher = ChecksumHasher::new();
    for (relative, path) in files {
        let bytes = fs::read(path).map_err(|error| {
            ConfigurationError::new(format!("cannot hash dependency content: {error}"))
        })?;
        update_length_prefixed(&mut hasher, relative.as_bytes());
        update_length_prefixed(&mut hasher, &bytes);
    }
    Ok(hasher.finish())
}

/// The sha256 checksum of one file.
///
/// REQ-PKG-0001
pub(crate) fn file_checksum(path: &Path) -> Result<String, ConfigurationError> {
    let bytes = fs::read(path).map_err(|error| {
        ConfigurationError::new(format!("cannot hash `{}`: {error}", path.display()))
    })?;
    Ok(sha256_checksum(&bytes))
}

fn collect_files(
    root: &Path,
    directory: &Path,
    files: &mut Vec<(String, PathBuf)>,
) -> Result<(), ConfigurationError> {
    let entries = fs::read_dir(directory).map_err(|error| {
        ConfigurationError::new(format!(
            "cannot inspect dependency `{}`: {error}",
            directory.display()
        ))
    })?;
    for entry in entries {
        let path = entry.map_err(|error| ConfigurationError::new(error.to_string()))?.path();
        if ignored_dependency_entry(&path) {
            continue;
        }
        if path.is_dir() {
            collect_files(root, &path, files)?;
        } else if path.is_file() {
            files.push(relative_file(root, path));
        }
    }
    Ok(())
}

/// `tests` directories hold tests, which are not part of a dependency's
/// content (ADR-0121); a change to a test must not change the checksum.
fn ignored_dependency_entry(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        matches!(name.to_str(), Some(".git" | "capsula" | "Actus.lock"))
            || (path.is_dir() && name == "tests")
    })
}

fn relative_file(root: &Path, path: PathBuf) -> (String, PathBuf) {
    let relative = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
    (relative, path)
}

/// Feeds `bytes` after their length, so that the end of a file name and the
/// start of its content can never be confused.
fn update_length_prefixed(hasher: &mut ChecksumHasher, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}
