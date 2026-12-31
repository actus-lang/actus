//! From the paths of a call to the input of a project request.

use std::path::{Path, PathBuf};

use crate::project::check::{ConformanceMode, SourceOverlay, project_entry};

use super::confinement::{Confinement, Refusal};
use super::overlays::FileText;
use crate::configuration::LoadPolicy;

/// The unsaved files of a call as the project check takes them, each path
/// confined to the root.
pub(super) fn overlay_set(
    confinement: &Confinement,
    files: &[FileText],
) -> Result<Vec<SourceOverlay>, Refusal> {
    files
        .iter()
        .map(|file| {
            Ok(SourceOverlay {
                path: confinement.unsaved_file(&file.path)?,
                content: Ok(file.text.clone()),
            })
        })
        .collect()
}

/// The source file `given` names: a file that exists, or a file that only an
/// unsaved file of the call provides.
pub(super) fn source_file(
    confinement: &Confinement,
    given: &str,
    overlays: &[SourceOverlay],
) -> Result<PathBuf, Refusal> {
    match confinement.existing(given) {
        Ok(path) => Ok(path),
        Err(refusal) => match confinement.unsaved_file(given) {
            Ok(path) if overlays.iter().any(|overlay| overlay.path == path) => Ok(path),
            _ => Err(refusal),
        },
    }
}

/// The entry file of the project whose `Actus.toml` governs `file`, so a
/// module file is analyzed as part of its whole project and not on its own.
/// `None` when no manifest governs the file; the error is the outcome of a
/// configuration that cannot be loaded.
pub(super) fn governing_entry(
    file: &Path,
    policy: &LoadPolicy,
) -> Option<Result<PathBuf, crate::project::check::CheckOutcome>> {
    let manifest = crate::configuration::find_manifest(file.parent()?)?;
    Some(project_entry(manifest.parent()?, ConformanceMode::Standard, policy))
}

/// The input string of a project request for `target`: the file itself, or
/// the entry file of the project when `target` is a project directory. The
/// error is the outcome of a configuration that cannot be loaded.
pub(super) fn input_for(
    target: &Path,
    mode: ConformanceMode,
    policy: &LoadPolicy,
) -> Result<String, crate::project::check::CheckOutcome> {
    if target.is_dir() {
        project_entry(target, mode, policy).map(|entry| entry.display().to_string())
    } else {
        Ok(target.display().to_string())
    }
}
