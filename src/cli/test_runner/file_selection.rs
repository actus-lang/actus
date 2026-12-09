//! `actus test --file <path>`: the value must select at least one test file of
//! the project (ADR-0127, REQ-CLI-0032).

use std::path::{Path, PathBuf};

use crate::configuration::CompilerConfiguration;

use super::TestOptions;
use super::collection::file_matches;
use super::layout::TestDirectory;

/// The options with `--file` checked against the test files of `directories`.
/// A value that names a file or directory of the project on disk, written from
/// the project root, from `./` or as an absolute path, is replaced by its path
/// relative to the project root, the form the test files are matched in. A
/// value that selects no test file is an error that names it and says why: it
/// does not exist, it is outside the project, or it is not a test file.
///
/// REQ-CLI-0032
pub(super) fn select_test_file(
    options: &TestOptions,
    configuration: &CompilerConfiguration,
    directories: &[TestDirectory],
) -> Result<TestOptions, String> {
    let Some(file) = options.file.as_deref() else { return Ok(options.clone()) };
    let project_root = configuration.project_root();
    let selection = project_path(file, project_root).unwrap_or_else(|| file.to_owned());
    let selected = directories.iter().flat_map(|directory| &directory.files).any(|path| {
        file_matches(&selection, path.strip_prefix(project_root).unwrap_or(path), options.exact)
    });
    if selected {
        return Ok(TestOptions { file: Some(selection), ..options.clone() });
    }
    Err(format!("`--file {file}` selects no test: {}", no_test_reason(file, project_root)))
}

/// The path of `file` relative to the project root, when `file` exists and is
/// inside the project.
fn project_path(file: &str, project_root: &Path) -> Option<String> {
    let path = on_disk(file, project_root).canonicalize().ok()?;
    let root = project_root.canonicalize().ok()?;
    Some(path.strip_prefix(root).ok()?.to_string_lossy().into_owned())
}

/// Why `file` selects no test file of the project.
fn no_test_reason(file: &str, project_root: &Path) -> String {
    let Ok(path) = on_disk(file, project_root).canonicalize() else {
        return format!("`{file}` does not exist");
    };
    match project_root.canonicalize() {
        Ok(root) if !path.starts_with(&root) => {
            format!("`{file}` is outside the project `{}`", root.display())
        }
        _ => format!(
            "`{file}` is not a test file of the project; test files are the `.act` files of \
             `tests/` and of the `tests` directory of a module"
        ),
    }
}

/// `file` as a path on disk: an absolute path as it is, a relative path from
/// the project root, which is the directory `actus test` runs in.
fn on_disk(file: &str, project_root: &Path) -> PathBuf {
    let path = Path::new(file);
    if path.is_absolute() { path.to_owned() } else { project_root.join(path) }
}
