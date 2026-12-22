use serde::Deserialize;

use super::error::CatalogError;
use crate::packages::identity::PackageName;

/// The one version of the format of `search.json` this compiler reads.
const FORMAT_VERSION: u64 = 1;

/// One package of the catalog (ADR-0144 rule S3). `description` is the text
/// the author wrote; everything else is computed by the registry.
///
/// REQ-CLI-0025
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct CatalogEntry {
    /// `<owner>/<name>`.
    pub name: String,
    /// The description of the newest version, absent when it has none.
    #[serde(default)]
    pub description: Option<String>,
    /// The newest version that is not yanked, and not a pre-release when
    /// there is such a version.
    pub version: String,
    /// Every version that is not yanked, oldest first.
    #[serde(default)]
    pub versions: Vec<String>,
    pub runtime: String,
    #[serde(default)]
    pub effects: Vec<String>,
    #[serde(default)]
    pub repository: Option<String>,
}

/// The packages of one registry, sorted by name.
///
/// REQ-CLI-0025
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Catalog {
    pub(super) packages: Vec<CatalogEntry>,
}

#[derive(Deserialize)]
struct RawCatalog {
    version: u64,
    packages: Vec<CatalogEntry>,
}

impl Catalog {
    /// Reads `search.json` found at `url`. The file is one object with the
    /// format `version` (only 1 is known: another is refused instead of
    /// guessed) and `packages`; every name must be `<owner>/<name>`. Fields
    /// this compiler does not know are ignored.
    ///
    /// REQ-CLI-0025
    pub(super) fn parse(url: &str, bytes: &[u8]) -> Result<Self, CatalogError> {
        let raw: RawCatalog = serde_json::from_slice(bytes)
            .map_err(|error| CatalogError::new(url, format!("not a valid search.json: {error}")))?;
        if raw.version != FORMAT_VERSION {
            return Err(CatalogError::new(
                url,
                format!(
                    "the catalog has format version {}, and this compiler reads version {FORMAT_VERSION}; update actus",
                    raw.version
                ),
            ));
        }
        for entry in &raw.packages {
            PackageName::parse(&entry.name).map_err(|problem| {
                CatalogError::new(url, format!("the package name `{}`: {problem}", entry.name))
            })?;
        }
        Ok(Self { packages: raw.packages })
    }

    /// Every package, in the order of the file.
    pub fn packages(&self) -> &[CatalogEntry] {
        &self.packages
    }

    /// The package named exactly `name`.
    ///
    /// REQ-CLI-0027
    pub fn find(&self, name: &str) -> Option<&CatalogEntry> {
        self.packages.iter().find(|entry| entry.name == name)
    }
}
