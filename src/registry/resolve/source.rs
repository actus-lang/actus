use crate::package_identity::PackageName;
use crate::registry::{IndexEntry, IndexError, RegistryReader};

/// Where the resolver reads the versions of a package from: the index of the
/// registry at `registry_url`. The resolver asks once per package and sorts
/// what it gets, so the order of the entries does not matter.
///
/// REQ-PKG-0022
pub trait IndexSource {
    /// Every version of `package` the registry lists, yanked ones included.
    fn versions(
        &self,
        registry_url: &str,
        package: &PackageName,
    ) -> Result<Vec<IndexEntry>, IndexError>;
}

/// Reads the index of each registry through a [`RegistryReader`], by the
/// transport of its URL scheme.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReaderIndexSource;

impl IndexSource for ReaderIndexSource {
    fn versions(
        &self,
        registry_url: &str,
        package: &PackageName,
    ) -> Result<Vec<IndexEntry>, IndexError> {
        RegistryReader::open(registry_url)?.versions(package)
    }
}
