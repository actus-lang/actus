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
        let mut command = Command::new(&self.compiler);
        command.args(arguments).current_dir(project);
        let output = crate::scratch::output(&mut command)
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
/// A published package is a library (ADR-0140), so `check --strict` starts from
/// its root file `lib.act` and checks every module that file reaches.
///
/// REQ-PKG-0052
pub(super) fn run_gates(runner: &dyn GateRunner, project: &Path) -> Result<(), PublishError> {
    let check = ["check".to_owned(), "--strict".to_owned()];
    runner.run(project, &check).map_err(|reason| PublishError::new("check --strict", reason))?;
    let test = ["test".to_owned(), "--strict".to_owned()];
    runner.run(project, &test).map_err(|reason| PublishError::new("test --strict", reason))
}
