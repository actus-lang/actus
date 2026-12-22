use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::project::check::SourceOverlay;

use super::outcome::ChangedFile;
use super::round_plan::Chosen;

/// The text of every source the rounds read: as it was on disk, and as the
/// fixes have made it. The rounds check these texts as overlays, and nothing
/// is written until they end (REQ-CLI-0003).
#[derive(Debug, Default)]
pub(super) struct FileTexts {
    files: BTreeMap<PathBuf, FileText>,
}

#[derive(Debug)]
struct FileText {
    spelled: PathBuf,
    original: String,
    current: String,
    fixes: usize,
}

impl FileTexts {
    /// The current text of the file whose canonical path is `key`, read from
    /// disk the first time. `spelled` is the path the diagnostics use.
    pub(super) fn text(&mut self, key: &Path, spelled: &Path) -> Result<&str, String> {
        if !self.files.contains_key(key) {
            let text = std::fs::read_to_string(key)
                .map_err(|error| format!("cannot read `{}`: {error}", spelled.display()))?;
            self.files.insert(
                key.to_path_buf(),
                FileText {
                    spelled: spelled.to_path_buf(),
                    original: text.clone(),
                    current: text,
                    fixes: 0,
                },
            );
        }
        Ok(&self.files[key].current)
    }

    /// The files the fixes changed, as overlays for the next check.
    pub(super) fn overlays(&self) -> Vec<SourceOverlay> {
        self.files
            .iter()
            .filter(|(_, file)| file.current != file.original)
            .map(|(key, file)| SourceOverlay {
                path: key.clone(),
                content: Ok(file.current.clone()),
            })
            .collect()
    }

    /// Applies the edits of `chosen`, each file's edits from the last to the
    /// first so the offsets of the check stay valid. Returns whether any text
    /// changed. The edits were validated against the texts when they were
    /// chosen.
    pub(super) fn apply(&mut self, chosen: &[Chosen]) -> bool {
        let mut per_file: BTreeMap<&Path, Vec<(usize, usize, &str)>> = BTreeMap::new();
        for fix in chosen {
            for (key, edit) in fix.keys.iter().zip(&fix.candidate.edits) {
                per_file.entry(key).or_default().push((
                    edit.span.start,
                    edit.span.end,
                    &edit.replacement,
                ));
            }
            let mut touched = fix.keys.clone();
            touched.sort();
            touched.dedup();
            for key in touched {
                if let Some(file) = self.files.get_mut(&key) {
                    file.fixes += 1;
                }
            }
        }
        let mut changed = false;
        for (key, mut edits) in per_file {
            edits.sort_unstable();
            let Some(file) = self.files.get_mut(key) else { continue };
            let mut text = file.current.clone();
            for (start, end, replacement) in edits.into_iter().rev() {
                text.replace_range(start..end, replacement);
            }
            changed |= text != file.current;
            file.current = text;
        }
        changed
    }

    /// The files whose text differs from the disk, in path order.
    pub(super) fn into_changed(self) -> Vec<ChangedFile> {
        self.files
            .into_iter()
            .filter(|(_, file)| file.current != file.original)
            .map(|(target, file)| ChangedFile {
                path: file.spelled,
                target,
                original: file.original,
                fixed: file.current,
                fixes: file.fixes,
            })
            .collect()
    }
}
