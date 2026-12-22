use std::path::{Path, PathBuf};

use crate::project::check::ProjectSourceRoots;

/// Why `actus fix` does not write a source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Refusal {
    /// It is not an `.act` file, or it does not exist (the manifest, the
    /// lockfile and anything else are never written).
    NotASource,
    /// It lies outside the project directory.
    OutsideProject,
    /// It belongs to the standard library or to a dependency.
    ForeignPackage,
}

impl Refusal {
    pub(super) const fn reason(self) -> &'static str {
        match self {
            Self::NotASource => "not an Actus source file",
            Self::OutsideProject => "outside the project directory",
            Self::ForeignPackage => "belongs to another package",
        }
    }
}

/// The canonical path of `path` when `actus fix` may write it: an existing
/// `.act` file inside the project directory that is no source of the standard
/// library or of a dependency recorded in `Actus.lock` (REQ-CLI-0005,
/// REQ-CLI-0010).
pub(super) fn writable_source(roots: &ProjectSourceRoots, path: &Path) -> Result<PathBuf, Refusal> {
    let canonical = std::fs::canonicalize(path).map_err(|_| Refusal::NotASource)?;
    if canonical.extension().is_none_or(|extension| extension != "act") || !canonical.is_file() {
        return Err(Refusal::NotASource);
    }
    if !canonical.starts_with(&roots.project_root) {
        return Err(Refusal::OutsideProject);
    }
    if roots.foreign_roots.iter().any(|root| canonical.starts_with(root)) {
        return Err(Refusal::ForeignPackage);
    }
    Ok(canonical)
}
