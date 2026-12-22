use std::fmt::{Display, Formatter};

/// What went wrong in a resolution.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResolveErrorKind {
    /// An index could not be read, or the registry does not serve the package.
    Index,
    /// No published version satisfies a requirement.
    NoVersion,
    /// The requirements on one package cannot be met by one version.
    Conflict,
    /// The selected version of a dependency performs effects its allow-list
    /// does not name.
    EffectNotAllowed,
}

/// A resolution that failed. The message names the package and the paths from
/// the root to every requirement involved.
///
/// REQ-PKG-0020, REQ-PKG-0021
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolveError {
    kind: ResolveErrorKind,
    message: String,
}

impl ResolveError {
    pub(super) fn new(kind: ResolveErrorKind, message: String) -> Self {
        Self { kind, message }
    }

    pub fn kind(&self) -> ResolveErrorKind {
        self.kind
    }
}

impl Display for ResolveError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ResolveError {}
