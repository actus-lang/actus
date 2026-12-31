/// What loading a project does when `Actus.lock` does not exist and the
/// project needs one (see `ActusLock::is_needed`). Loading never writes the
/// lockfile: only `actus lock`, `actus new` and `actus init` do. An existing
/// lockfile is always validated against the manifest, whatever the policy: an
/// out-of-date lockfile is the same `E1800` failure under every variant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MissingLockfile {
    /// A needed lockfile that is missing is the `E1800` failure
    /// `Actus.lock is missing; run `actus lock` to create it`. Used by the
    /// commands that check, build, run, test or publish the project.
    Require,
    /// A missing lockfile is not a failure. Used by the language server,
    /// `fmt` and `conformance`, which do not depend on the lock.
    Ignore,
}

/// How a command loads a project: what it does about a missing `Actus.lock`
/// and which registry context it hands to the registry packages of the
/// lockfile.
///
/// A command that builds loads under [`LoadPolicy::require`] with the context
/// of its command line, so the packages the cache lacks are downloaded (unless
/// the context is offline). A command that only reads the project, such as the
/// language server, loads under [`LoadPolicy::ignore`]: it uses cached packages
/// and never downloads, whatever the context says.
///
/// REQ-PKG-0035
#[derive(Clone, Debug)]
pub(crate) struct LoadPolicy {
    missing_lockfile: MissingLockfile,
    registry: crate::packages::registry::RegistryContext,
}

impl Default for LoadPolicy {
    /// A read-only policy with a context that never downloads.
    fn default() -> Self {
        Self::ignore_without_registry()
    }
}

impl LoadPolicy {
    pub(crate) fn require(registry: crate::packages::registry::RegistryContext) -> Self {
        Self { missing_lockfile: MissingLockfile::Require, registry }
    }

    pub(crate) fn ignore(registry: crate::packages::registry::RegistryContext) -> Self {
        Self { missing_lockfile: MissingLockfile::Ignore, registry }
    }

    pub(crate) fn missing_lockfile(&self) -> MissingLockfile {
        self.missing_lockfile
    }

    pub(crate) fn registry(&self) -> &crate::packages::registry::RegistryContext {
        &self.registry
    }

    /// The policy of the public loading functions that take no policy: a
    /// context without a cache, which never downloads.
    pub(crate) fn require_without_registry() -> Self {
        Self::require(crate::packages::registry::RegistryContext::default())
    }

    pub(crate) fn ignore_without_registry() -> Self {
        Self::ignore(crate::packages::registry::RegistryContext::default())
    }
}
