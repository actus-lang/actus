use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::source_map::canonical_path;

/// Unsaved source text for one check (ADR-0127): each entry replaces the
/// contents of one `.act` file, or adds a file that is not on disk yet. The set
/// is fixed when the compilation session is created and nothing is written.
///
/// Keys are normalized by [`overlay_key`], so every spelling of one path finds
/// the same entry. Manifests and lockfiles are not overlaid.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct SourceOverlays {
    files: BTreeMap<PathBuf, String>,
}

impl SourceOverlays {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Adds `source` as the text of `path`; a later entry for the same file
    /// replaces the earlier one.
    pub(crate) fn insert(&mut self, path: &Path, source: impl Into<String>) {
        self.files.insert(overlay_key(path), source.into());
    }

    pub(crate) fn text(&self, path: &Path) -> Option<&str> {
        if self.files.is_empty() {
            return None;
        }
        self.files.get(&overlay_key(path)).map(String::as_str)
    }

    /// The names of the overlaid files directly inside `directory`, in
    /// lexical order.
    pub(crate) fn file_names_in(&self, directory: &Path) -> Vec<std::ffi::OsString> {
        if self.files.is_empty() {
            return Vec::new();
        }
        let directory = canonical_path(directory);
        self.files
            .keys()
            .filter(|key| key.parent() == Some(directory.as_path()))
            .filter_map(|key| key.file_name().map(ToOwned::to_owned))
            .collect()
    }
}

/// The identity of a source file for overlays. A file that exists is its
/// canonical path. A file that does not exist yet is the canonical path of its
/// parent directory joined with its file name, so a new file in an existing
/// directory has one stable key. A file in a directory that does not exist
/// keeps its absolute spelling: new directories are not overlaid.
pub(crate) fn overlay_key(path: &Path) -> PathBuf {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return canonical;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        let parent = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
        if let Ok(parent) = std::fs::canonicalize(parent) {
            return parent.join(name);
        }
    }
    canonical_path(path)
}
