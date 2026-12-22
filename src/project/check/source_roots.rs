use std::path::PathBuf;

use crate::configuration::LoadPolicy;

use super::configuration_input::configuration_finding_for_input;
use super::conformance_mode::ConformanceMode;

/// The directories that tell the sources of a project from the sources of
/// another package: what `actus fix` may write and what it must leave alone
/// (REQ-CLI-0005, REQ-CLI-0010). Every path is canonical.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ProjectSourceRoots {
    /// The directory of the project's manifest, or the current directory of a
    /// file checked outside a project.
    pub(crate) project_root: PathBuf,
    /// The source roots of the dependencies recorded in `Actus.lock` and of
    /// the standard library: sources of other packages, which may lie inside
    /// the project directory.
    pub(crate) foreign_roots: Vec<PathBuf>,
}

impl ProjectSourceRoots {
    /// The roots of the project `input` belongs to, or of the current
    /// directory. `None` when its configuration cannot be loaded: the check
    /// then reports that failure itself. The lockfile is read, never written.
    pub(crate) fn of_input(
        input: Option<&str>,
        mode: ConformanceMode,
        policy: &LoadPolicy,
    ) -> Option<Self> {
        let configuration = configuration_finding_for_input(input, mode, policy).ok()?;
        let mut foreign_roots: Vec<PathBuf> = configuration
            .dependency_roots()
            .values()
            .map(PathBuf::as_path)
            .chain(configuration.runtime_source_root())
            .chain(configuration.runtime_module_roots().values().map(PathBuf::as_path))
            .filter_map(|root| std::fs::canonicalize(root).ok())
            .collect();
        foreign_roots.sort();
        foreign_roots.dedup();
        let project_root = std::fs::canonicalize(configuration.project_root()).ok()?;
        Some(Self { project_root, foreign_roots })
    }
}
