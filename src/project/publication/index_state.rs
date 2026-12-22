use super::error::PublishError;
use crate::packages::identity::PackageName;
use crate::packages::registry::{IndexEntry, IndexError, RegistryConfig, RegistryReader};

/// What the registry already holds about the package and its owner.
pub(super) struct ExistingIndex {
    pub(super) reader: RegistryReader,
    pub(super) config: RegistryConfig,
    /// The versions already published, in file order.
    pub(super) entries: Vec<IndexEntry>,
    /// The text of the index file, empty for a package that is new.
    pub(super) index_text: String,
    /// The names of the owner's packages, from `owners/<owner>`.
    pub(super) owner_names: Vec<String>,
}

/// Reads `config.json`, the index file of `package` and the names of its
/// owner from the registry at `base_url`. With `offline`, only a registry that
/// is a directory (`file://`, such as a checkout of the index repository) is
/// read.
///
/// REQ-PKG-0051, REQ-PKG-0054
pub(super) fn read_existing(
    base_url: &str,
    package: &PackageName,
    offline: bool,
) -> Result<ExistingIndex, PublishError> {
    let refuse = |error: IndexError| PublishError::new("registry", error.to_string());
    if offline && !base_url.starts_with("file://") {
        return Err(refuse(IndexError::offline(base_url)));
    }
    let reader = RegistryReader::open(base_url).map_err(refuse)?;
    let config = reader.config().map_err(refuse)?;
    let (entries, index_text) = match reader.versions(package) {
        Ok(entries) => (entries, reader.index_text(package).map_err(refuse)?),
        Err(error) if error.is_missing() => (Vec::new(), String::new()),
        Err(error) => return Err(refuse(error)),
    };
    let owner_names = reader.owner_names(package.owner()).map_err(refuse)?;
    Ok(ExistingIndex { reader, config, entries, index_text, owner_names })
}
