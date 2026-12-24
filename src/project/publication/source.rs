use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use super::error::PublishError;
use crate::packages::archive::archived_files;

/// Where a package is published from: the commit and the directory of the
/// package inside its work tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Source {
    /// The 40 hex digits of the commit `HEAD` names.
    pub(super) commit: String,
    /// The directory of the package relative to the root of the work tree,
    /// with `/` separators; empty at the root.
    pub(super) directory: String,
}

/// The gate `source` (ADR-0142 rule O9): the package is inside a git work tree
/// with a commit, and every file the archive holds is tracked and equal to
/// `HEAD`. A file outside the archive may change freely.
///
/// REQ-PKG-0075, REQ-PKG-0076
pub(super) fn read_source(project: &Path) -> Result<Source, PublishError> {
    let missing = |detail: &str| {
        PublishError::new(
            "source",
            format!(
                "publishing to a remote registry needs the package in a git repository with a commit, so the registry can build it from that commit ({detail})"
            ),
        )
    };
    let inside =
        git(project, &["rev-parse", "--is-inside-work-tree"]).map_err(|detail| missing(&detail))?;
    if inside != "true" {
        return Err(missing("the package is not inside a git work tree"));
    }
    let commit = git(project, &["rev-parse", "--verify", "HEAD"])
        .map_err(|detail| missing(&format!("no commit: {detail}")))?;
    let prefix =
        git(project, &["rev-parse", "--show-prefix"]).map_err(|detail| missing(&detail))?;
    let directory = prefix.trim_end_matches('/').to_owned();
    let files =
        archived_files(project).map_err(|error| PublishError::new("source", error.to_string()))?;
    let changed = changed_files(project, &directory, &files)?;
    if !changed.is_empty() {
        return Err(PublishError::new(
            "source",
            format!(
                "the archive holds files that are untracked, ignored or changed since the commit, so the registry could not build the same archive from it; commit them or remove them: {}",
                changed.join(", ")
            ),
        ));
    }
    Ok(Source { commit, directory })
}

/// The archived files (package-relative, sorted) that are not tracked, or that
/// differ from `HEAD` in the work tree or the index.
///
/// REQ-PKG-0076
fn changed_files(
    project: &Path,
    directory: &str,
    files: &[String],
) -> Result<Vec<String>, PublishError> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let tracked = git_list(project, &["ls-files", "-z"])?;
    let mut changed: BTreeSet<String> =
        files.iter().filter(|file| !tracked.contains(*file)).cloned().collect();
    let status = git_list(project, &["status", "--porcelain=v1", "-z", "--no-renames"])?;
    let prefix = if directory.is_empty() { String::new() } else { format!("{directory}/") };
    for entry in &status {
        let Some(path) = entry.get(3..) else { continue };
        let relative = path.strip_prefix(&prefix).unwrap_or(path);
        if files.iter().any(|file| file == relative) {
            changed.insert(relative.to_owned());
        }
    }
    Ok(changed.into_iter().collect())
}

/// Runs `git <arguments> -- .` in the package directory and returns the
/// NUL-separated entries of its output. The whole package is listed, not each
/// archived file, so the command line stays short however many files there are.
fn git_list(project: &Path, arguments: &[&str]) -> Result<BTreeSet<String>, PublishError> {
    let mut command = git_command(project);
    command.args(arguments).args(["--", "."]);
    let output = run(command).map_err(|detail| PublishError::new("source", detail))?;
    Ok(output.split('\0').filter(|entry| !entry.is_empty()).map(str::to_owned).collect())
}

fn git(project: &Path, arguments: &[&str]) -> Result<String, String> {
    let mut command = git_command(project);
    command.args(arguments);
    run(command).map(|text| text.trim().to_owned())
}

/// `git` in `project`, as a child process without a shell, with every `GIT_*`
/// variable removed so that a surrounding git hook or `GIT_DIR` cannot point it
/// at another repository.
fn git_command(project: &Path) -> Command {
    let mut command = Command::new("git");
    command.current_dir(project);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    command
}

fn run(mut command: Command) -> Result<String, String> {
    let output = crate::scratch::output(&mut command)
        .map_err(|error| format!("cannot run `git`: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
