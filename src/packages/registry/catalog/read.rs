use super::catalog_file::Catalog;
use super::error::CatalogError;
use crate::packages::registry::RegistryReader;

/// Reads `search.json` of the registry at `base_url` through the transport of
/// its scheme (`file://` or `https://`). A registry without the file is an
/// error that says so; a file of a format version other than 1 is refused.
///
/// REQ-CLI-0025
pub fn read_catalog(base_url: &str) -> Result<Catalog, CatalogError> {
    let reader = RegistryReader::open(base_url)
        .map_err(|error| CatalogError::new(base_url, error.to_string()))?;
    read_catalog_with(&reader)
}

/// Reads and parses the catalog of `reader`.
///
/// REQ-CLI-0025
pub(super) fn read_catalog_with(reader: &RegistryReader) -> Result<Catalog, CatalogError> {
    let url = reader.search_url();
    let bytes = reader.search_file().map_err(|error| {
        if error.is_missing() {
            CatalogError::new(&url, "the registry has no search.json")
        } else {
            CatalogError::new(&url, error.to_string())
        }
    })?;
    Catalog::parse(&url, &bytes)
}
