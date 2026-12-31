//! The entry file of a project directory.

use std::path::{Path, PathBuf};

use crate::configuration::LoadPolicy;

use super::configuration_input::{configuration_finding_for_input, entry_path};
use super::conformance_mode::ConformanceMode;
use super::request::CheckOutcome;

/// The entry file of the project whose root is `directory`: the file a check
/// of that project starts from. The configuration is loaded under the
/// `Require` lockfile policy, as a check loads it, and nothing is written. A
/// configuration that cannot be loaded gives the outcome a check would report.
pub(crate) fn project_entry(
    directory: &Path,
    mode: ConformanceMode,
    policy: &LoadPolicy,
) -> Result<PathBuf, CheckOutcome> {
    let input = directory.display().to_string();
    match configuration_finding_for_input(Some(&input), mode, policy) {
        Ok(configuration) => Ok(entry_path(&configuration, None)),
        Err(finding) => Err(CheckOutcome {
            status: 1,
            input,
            strict: mode.is_strict(),
            findings: vec![finding],
        }),
    }
}
