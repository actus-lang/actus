use serde::Deserialize;

use super::error::IndexError;
use crate::package_identity::{PackageName, Version};

/// The placeholders of the download template, in the order they are filled.
const TEMPLATE_PLACEHOLDERS: [&str; 3] = ["{owner}", "{name}", "{version}"];

/// The `config.json` of a registry: where archives are downloaded from.
///
/// REQ-PKG-0012
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistryConfig {
    download_template: String,
}

#[derive(Deserialize)]
struct RawConfig {
    dl: String,
}

impl RegistryConfig {
    /// Reads `config.json`. `dl` is the required download template: an
    /// `https://` or `file://` URL that holds `{owner}`, `{name}` and
    /// `{version}`. Other fields are ignored.
    ///
    /// REQ-PKG-0012, REQ-PKG-0015
    pub(super) fn parse(url: &str, bytes: &[u8]) -> Result<Self, IndexError> {
        let raw: RawConfig = serde_json::from_slice(bytes)
            .map_err(|error| IndexError::new(url, format!("not a valid config.json: {error}")))?;
        let template = raw.dl;
        if !(template.starts_with("https://") || template.starts_with("file://")) {
            return Err(IndexError::new(
                url,
                format!(
                    "`dl` is `{template}`; a download template starts with `https://` or `file://`"
                ),
            ));
        }
        if let Some(missing) = TEMPLATE_PLACEHOLDERS.iter().find(|name| !template.contains(**name))
        {
            return Err(IndexError::new(
                url,
                format!("`dl` is `{template}`; a download template holds {missing}"),
            ));
        }
        Ok(Self { download_template: template })
    }

    /// The download template, for example
    /// `https://packages.example.com/{owner}/{name}/{version}.tar`.
    pub fn download_template(&self) -> &str {
        &self.download_template
    }

    /// The URL of the archive of one version.
    ///
    /// REQ-PKG-0012
    pub fn archive_url(&self, package: &PackageName, version: &Version) -> String {
        self.download_template
            .replace("{owner}", package.owner())
            .replace("{name}", package.name())
            .replace("{version}", &version.to_string())
    }
}
