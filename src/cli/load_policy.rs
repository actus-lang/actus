//! How the commands load a project: the one place of the command line that
//! reads the environment for registry packages (`ACTUS_HOME`, `HOME`,
//! `LOCALAPPDATA`), through `RegistryContext::from_environment`.

use crate::configuration::LoadPolicy;
use crate::packages::registry::RegistryContext;

/// The policy of a command that builds, checks or tests the project: a needed
/// lockfile must exist, and the registry packages it names are downloaded when
/// the cache lacks them, unless `offline` (`--offline`) says no network.
pub(super) fn require(offline: bool) -> LoadPolicy {
    LoadPolicy::require(RegistryContext::from_environment(offline))
}

/// The policy of a command that only reads the project and does not depend on
/// the lock (`fmt`, `conformance`): a missing lockfile is ignored and nothing
/// is downloaded.
pub(super) fn ignore() -> LoadPolicy {
    LoadPolicy::ignore(RegistryContext::from_environment(true))
}

/// The policy of a command that checks the project but writes no file, as the
/// agent server promises: the registry packages come from the cache and are
/// never downloaded.
pub(super) fn require_cached_only() -> LoadPolicy {
    LoadPolicy::require(RegistryContext::from_environment(true))
}
