use std::path::{Path, PathBuf};
use std::process::Command;

use super::error::PublishError;

/// Runs the checks of a project that a publication requires. The command line
/// runs the compiler itself; a test can stand another runner in.
pub trait GateRunner {
    /// Runs `actus <arguments>` in `project`; an error is the output of the
    /// failure.
    fn run(&self, project: &Path, arguments: &[String]) -> Result<(), String>;
}

/// Runs the gates by starting the compiler as a child process in the project
/// directory, so each gate is exactly the command a person would run.
#[derive(Clone, Debug)]
pub struct ProcessGates {
    compiler: PathBuf,
}

impl ProcessGates {
    pub fn new(compiler: PathBuf) -> Self {
        Self { compiler }
    }
}

impl GateRunner for ProcessGates {
    fn run(&self, project: &Path, arguments: &[String]) -> Result<(), String> {
        let output = Command::new(&self.compiler)
            .args(arguments)
            .current_dir(project)
            .output()
            .map_err(|error| format!("cannot run `{}`: {error}", self.compiler.display()))?;
        if output.status.success() {
            return Ok(());
        }
        let mut text = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        if text.is_empty() {
            text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        }
        Err(text)
    }
}

/// `check --strict` and `test --strict` in `project`, in this order. The
/// strict check carries the documentation rule (E1840) and the source-limit and
/// structure findings of a package, so it is the conformance gate of a package;
/// `actus conformance` itself scans the compiler's repository and is not run.
///
/// `actus check` has no entry file in a library package, so the check names the
/// facade of the first module: a strict check of a file checks every
/// production file of its package. This is a workaround until `check` and
/// `test` support library projects, and it is the only place that knows it.
///
/// REQ-PKG-0052
pub(super) fn run_gates(
    runner: &dyn GateRunner,
    project: &Path,
    source_root: &Path,
) -> Result<(), PublishError> {
    let facade = first_facade(project, source_root).ok_or_else(|| {
        PublishError::new("check --strict", "the package has no module with a facade to check")
    })?;
    let check = ["check".to_owned(), "--strict".to_owned(), facade];
    runner.run(project, &check).map_err(|reason| PublishError::new("check --strict", reason))?;
    let test = ["test".to_owned(), "--strict".to_owned()];
    runner.run(project, &test).map_err(|reason| PublishError::new("test --strict", reason))
}

/// The facade of the first module (a directory with `<name>/<name>.act`, or a
/// file other than `main.act`), relative to `project`.
fn first_facade(project: &Path, source_root: &Path) -> Option<String> {
    let mut modules = std::fs::read_dir(source_root)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter_map(|path| {
            let name = path.file_stem()?.to_str()?.to_owned();
            let facade = if path.is_dir() {
                path.join(format!("{name}.act"))
            } else if path.extension().is_some_and(|extension| extension == "act") && name != "main"
            {
                path.clone()
            } else {
                return None;
            };
            facade.is_file().then_some(facade)
        })
        .collect::<Vec<_>>();
    modules.sort();
    let facade = modules.into_iter().next()?;
    let relative = facade.strip_prefix(project).unwrap_or(&facade);
    Some(relative.to_string_lossy().replace('\\', "/"))
}
