use crate::packages::identity::{PackageName, VersionConstraint};

/// One registry dependency of the root manifest or of a local package of it,
/// the input of a resolution.
///
/// REQ-PKG-0019
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RootRequirement {
    /// The local names of the path packages between the root manifest and the
    /// manifest that declares the dependency; empty for the root manifest.
    pub via: Vec<String>,
    /// The key of the dependency in the manifest that declares it.
    pub local_name: String,
    pub package: PackageName,
    pub requirement: VersionConstraint,
    /// The base URL of the registry the package comes from.
    pub registry_url: String,
}
