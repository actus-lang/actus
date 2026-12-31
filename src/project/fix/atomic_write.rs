use std::path::Path;

use crate::scratch::{FileAccess, replace_file};

/// Replaces the file at `path` with `text` as a whole (REQ-CLI-0003): a reader, or a failure,
/// sees the old file or the new one, never part of either. The mode of the old file is kept.
pub(super) fn write_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    replace_file(path, text.as_bytes(), FileAccess::AsBefore)
}
