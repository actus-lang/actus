use std::fs;
use std::io::Write;
use std::path::Path;

/// Replaces the file at `path` with `text` through a temporary file in the
/// same directory that is renamed over it (REQ-CLI-0003): a reader, or a
/// failure, sees the old file or the new one, never part of either. The mode
/// of the old file is kept; the temporary file is removed on failure.
pub(super) fn write_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = path.with_file_name(format!(".{name}.actus-fix-{}.tmp", std::process::id()));
    let result = write_and_replace(path, &temporary, text);
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn write_and_replace(path: &Path, temporary: &Path, text: &str) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(temporary)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::set_permissions(temporary, fs::metadata(path)?.permissions())?;
    fs::rename(temporary, path)
}
