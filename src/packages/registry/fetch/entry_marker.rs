use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::packages::integrity::ChecksumHasher;

/// The name of the marker file in a cache entry, next to the `package`
/// directory.
pub(super) const MARKER_FILE: &str = "marker.toml";
/// The directory of a cache entry that holds the extracted package.
pub(super) const PACKAGE_DIRECTORY: &str = "package";

/// What a cache entry records about itself: the `sha256` of the archive it was
/// extracted from, and the `sha256` of the extracted files as they were
/// written.
///
/// REQ-PKG-0026, REQ-PKG-0029
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EntryMarker {
    pub(super) archive: String,
    pub(super) content: String,
}

impl EntryMarker {
    pub(super) fn write(&self, entry: &Path) -> Result<(), String> {
        let text = toml::to_string(self).map_err(|error| error.to_string())?;
        fs::write(entry.join(MARKER_FILE), text).map_err(|error| error.to_string())
    }

    pub(super) fn read(entry: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(entry.join(MARKER_FILE))
            .map_err(|error| format!("cannot read the marker: {error}"))?;
        toml::from_str(&text).map_err(|error| format!("the marker is not valid: {error}"))
    }
}

/// The sha256 of every directory and regular file under `root`, by relative
/// path in sorted order. A link or any other kind of entry is an error, so a
/// cache entry that gained one no longer matches.
///
/// REQ-PKG-0029
pub(super) fn content_checksum(root: &Path) -> Result<String, String> {
    let mut items = Vec::new();
    collect(root, root, &mut items)?;
    items.sort_by(|left, right| left.0.cmp(&right.0));
    let mut hasher = ChecksumHasher::new();
    for (relative, path, is_file) in items {
        feed(&mut hasher, if is_file { b"f" } else { b"d" });
        feed(&mut hasher, relative.as_bytes());
        if is_file {
            let bytes =
                fs::read(&path).map_err(|error| format!("cannot read `{relative}`: {error}"))?;
            feed(&mut hasher, &bytes);
        }
    }
    Ok(hasher.finish())
}

fn collect(
    root: &Path,
    directory: &Path,
    items: &mut Vec<(String, PathBuf, bool)>,
) -> Result<(), String> {
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("cannot read `{}`: {error}", directory.display()))?;
    for entry in entries {
        let path = entry.map_err(|error| error.to_string())?.path();
        let relative = path
            .strip_prefix(root)
            .map_err(|error| error.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("cannot inspect `{relative}`: {error}"))?;
        if metadata.is_dir() {
            items.push((relative, path.clone(), false));
            collect(root, &path, items)?;
        } else if metadata.is_file() {
            items.push((relative, path, true));
        } else {
            return Err(format!("`{relative}` is not a regular file or directory"));
        }
    }
    Ok(())
}

fn feed(hasher: &mut ChecksumHasher, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}
