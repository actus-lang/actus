use std::path::Path;

/// `path` relative to the current directory when it lies below it, as a
/// terminal user reads it; otherwise the path as given. The separator is `/`
/// on every platform, so the output of `actus fix` and the headers of its
/// unified diff are the same on Windows as elsewhere (bug #170).
pub(crate) fn display_path(path: &Path) -> String {
    let shown = std::env::current_dir()
        .ok()
        .and_then(|current| path.strip_prefix(current).ok().map(Path::to_path_buf))
        .filter(|relative| !relative.as_os_str().is_empty())
        .unwrap_or_else(|| path.to_path_buf())
        .display()
        .to_string();
    if cfg!(windows) { shown.replace('\\', "/") } else { shown }
}
