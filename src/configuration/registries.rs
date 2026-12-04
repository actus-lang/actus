//! The registries a manifest names (ADR-0139 rule R5).
//!
//! `[registries]` maps a name to a base URL. A dependency without `registry`
//! comes from the default registry.

use std::collections::BTreeMap;

use super::ConfigurationError;

/// The registry a dependency without `registry = "<name>"` comes from.
pub(crate) const DEFAULT_REGISTRY_URL: &str = "https://packages.actus-lang.org";

/// The only URL schemes of a registry base URL.
const REGISTRY_URL_SCHEMES: [&str; 2] = ["https://", "file://"];

/// Checks every entry of `[registries]`: the name is not empty and the base
/// URL is `https://` or `file://` with something after the scheme.
///
/// REQ-PKG-0010
pub(crate) fn validate_registries(
    registries: &BTreeMap<String, String>,
) -> Result<(), ConfigurationError> {
    for (name, url) in registries {
        if name.trim().is_empty() {
            return Err(ConfigurationError::new("a registry in `[registries]` has no name"));
        }
        let has_location = REGISTRY_URL_SCHEMES.iter().any(|scheme| {
            url.strip_prefix(scheme).is_some_and(|rest| {
                !rest.is_empty() && !rest.chars().any(|character| character.is_whitespace())
            })
        });
        if !has_location {
            return Err(ConfigurationError::new(format!(
                "registry `{name}` has the base URL `{url}`; a registry base URL starts with `https://` or `file://`"
            )));
        }
    }
    Ok(())
}

/// The base URL of the registry a dependency names: the `[registries]` entry
/// of `registry`, or the default registry when the dependency names none.
///
/// REQ-PKG-0010
pub(crate) fn registry_base_url(
    registries: &BTreeMap<String, String>,
    registry: Option<&str>,
) -> Result<String, String> {
    let Some(name) = registry else {
        return Ok(DEFAULT_REGISTRY_URL.to_owned());
    };
    registries.get(name).cloned().ok_or_else(|| {
        format!(
            "registry `{name}` is not declared; add `{name} = \"<base URL>\"` to `[registries]`"
        )
    })
}
