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
