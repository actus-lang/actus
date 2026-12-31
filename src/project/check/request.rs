use std::path::PathBuf;

use crate::configuration::LoadPolicy;

use super::conformance_mode::ConformanceMode;
use super::finding::Finding;

/// The text of one file that replaces the file on disk for the check, such as
/// an unsaved editor buffer. `content` is the failure to read it when the
/// front end could not obtain it; the check reports that failure as it
/// reports a file that cannot be read.
#[derive(Debug)]
pub(crate) struct SourceOverlay {
    pub(crate) path: PathBuf,
    pub(crate) content: std::io::Result<String>,
}

/// What to check. The check reads the project from disk, except for the files
/// named by `overlays`; nothing is written.
#[derive(Debug)]
pub(crate) struct CheckRequest {
    /// The file or project directory to check; `None` checks the project of
    /// the current directory.
    pub(crate) input: Option<String>,
    pub(crate) mode: ConformanceMode,
    pub(crate) overlays: Vec<SourceOverlay>,
    /// How the project is loaded: the lockfile policy and the registry context.
    pub(crate) policy: LoadPolicy,
}

/// The result of one project check.
#[derive(Debug)]
pub(crate) struct CheckOutcome {
    /// The exit status of the check: `0` when the input is valid.
    pub(crate) status: i32,
    /// The input as a success line names it; a failure before the entry file
    /// is known names the input argument, or the project directory.
    pub(crate) input: String,
    pub(crate) strict: bool,
    /// The findings in the order a terminal prints them.
    pub(crate) findings: Vec<Finding>,
}

impl CheckOutcome {
    pub(crate) const fn success(&self) -> bool {
        self.status == 0
    }
}
