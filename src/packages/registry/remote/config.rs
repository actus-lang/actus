use serde::Deserialize;

use super::error::IndexError;
use crate::packages::identity::{PackageName, Version};

/// The placeholders of the download template, in the order they are filled.
const TEMPLATE_PLACEHOLDERS: [&str; 3] = ["{owner}", "{name}", "{version}"];

/// The `config.json` of a registry: where archives are downloaded from.
///
/// REQ-PKG-0012
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistryConfig {
    download_template: String,
    service: Option<String>,
}

#[derive(Deserialize)]
struct RawConfig {
    dl: String,
    service: Option<String>,
}

impl RegistryConfig {
    /// Reads `config.json`. `dl` is the required download template: an
    /// `https://` or `file://` URL that holds `{owner}`, `{name}` and
    /// `{version}`. The optional `service` is an `https://` base URL (REQ-PKG-0080).
    /// Other fields are ignored.
    ///
    /// REQ-PKG-0012, REQ-PKG-0015, REQ-PKG-0080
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
        let service = raw.service.map(|service| parse_service(url, &service)).transpose()?;
        Ok(Self { download_template: template, service })
    }

    /// The base URL of the registry's service (`service` of `config.json`,
    /// ADR-0143), without a trailing slash; `None` for a registry that has no
    /// service and cannot be signed in to or published to directly.
    ///
    /// REQ-PKG-0080
    pub fn service(&self) -> Option<&str> {
        self.service.as_deref()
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

fn parse_service(config_url: &str, service: &str) -> Result<String, IndexError> {
    let location = service.strip_prefix("https://").unwrap_or_default();
    if location.is_empty() || location.chars().any(char::is_whitespace) {
        return Err(IndexError::new(
            config_url,
            format!("`service` is `{service}`; a service base URL starts with `https://`"),
        ));
    }
    Ok(service.trim_end_matches('/').to_owned())
}
