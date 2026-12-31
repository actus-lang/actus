use std::ffi::OsStr;
use std::path::PathBuf;

use crate::packages::identity::{PackageName, Version};
use crate::packages::integrity::sha256_checksum;

/// The directory name of one registry in the cache: its host, for people who
/// look at the cache, and the first 16 hex digits of the sha256 of its base
/// URL, so that two registries on one host never share a directory.
///
/// REQ-PKG-0026
pub(super) fn registry_key(registry_url: &str) -> String {
    let normalized = registry_url.trim_end_matches('/');
    let rest = normalized.split_once("://").map_or(normalized, |(_, rest)| rest);
    let host: String = rest
        .split(['/', ':'])
        .next()
        .unwrap_or_default()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '.' || character == '-' {
                character.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let host = if host.is_empty() { "local".to_owned() } else { host };
    let digest = sha256_checksum(normalized.as_bytes());
    let hex = digest.strip_prefix("sha256:").unwrap_or(&digest);
    format!("{host}-{}", &hex[..16])
}

/// The directory of one cached package version, under `cache_root`:
/// `registry/<registry key>/<owner>/<name>/<version>`.
///
/// REQ-PKG-0026
pub(super) fn entry_directory(
    cache_root: &std::path::Path,
    registry_url: &str,
    package: &PackageName,
    version: &Version,
) -> PathBuf {
    cache_root
        .join("registry")
        .join(registry_key(registry_url))
        .join(package.owner())
        .join(package.name())
        .join(version.to_string())
}

/// The default cache root from the three variables the toolchain already
/// uses: `ACTUS_HOME` (the cache is `<ACTUS_HOME>/cache`), otherwise
/// `%LOCALAPPDATA%\Actus\cache` on Windows and `~/.actus/cache` elsewhere, as
/// the installer lays out the toolchain. `None` when none of them is set.
///
/// REQ-PKG-0031
pub fn default_cache_root(
    actus_home: Option<&OsStr>,
    home: Option<&OsStr>,
    local_app_data: Option<&OsStr>,
) -> Option<PathBuf> {
    default_actus_home(actus_home, home, local_app_data).map(|directory| directory.join("cache"))
}

/// The Actus home directory, where the cache and `credentials.toml` live:
/// `ACTUS_HOME`, otherwise `%LOCALAPPDATA%\Actus` on Windows and `~/.actus`
/// elsewhere. `None` when none of the variables is set.
///
/// REQ-PKG-0031
pub fn default_actus_home(
    actus_home: Option<&OsStr>,
    home: Option<&OsStr>,
    local_app_data: Option<&OsStr>,
) -> Option<PathBuf> {
    if let Some(actus_home) = actus_home.filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(actus_home));
    }
    if cfg!(windows) {
        let base = local_app_data.filter(|value| !value.is_empty())?;
        return Some(PathBuf::from(base).join("Actus"));
    }
    let home = home.filter(|value| !value.is_empty())?;
    Some(PathBuf::from(home).join(".actus"))
}

/// [`default_cache_root`] with the process environment. Only a command that
/// starts a fetch calls this; the fetch layer takes the root as a parameter.
pub fn cache_root_from_environment() -> Option<PathBuf> {
    default_cache_root(
        std::env::var_os("ACTUS_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
        std::env::var_os("LOCALAPPDATA").as_deref(),
    )
}

/// [`default_actus_home`] with the process environment.
pub fn actus_home_from_environment() -> Option<PathBuf> {
    default_actus_home(
        std::env::var_os("ACTUS_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
        std::env::var_os("LOCALAPPDATA").as_deref(),
    )
}
