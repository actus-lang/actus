//! The value checks of the optional `[package]` keys `minimum_compiler` (ADR-0139
//! rule R11), `repository` (ADR-0142 rule O8) and `description` (ADR-0144 rule S1).

use super::model::ActusManifest;
use crate::configuration::ConfigurationError;

const PREFIX: &str = "https://github.com/";
const FORM: &str = "https://github.com/<account>/<repository>";

/// A package whose `minimum_compiler` is newer than the running compiler is
/// refused: it needs a compiler this one is not (`E1800`, at the value). A
/// value that is not a version is reported where the manifest is published.
///
/// REQ-PKG-0069
pub(super) fn validate_minimum_compiler(
    manifest: &ActusManifest,
) -> Result<(), ConfigurationError> {
    let Some(text) = manifest.package.minimum_compiler.as_deref() else { return Ok(()) };
    let (Ok(needed), Ok(running)) = (
        crate::packages::identity::Version::parse(text),
        crate::packages::identity::Version::parse(env!("CARGO_PKG_VERSION")),
    ) else {
        return Ok(());
    };
    if needed > running {
        return Err(ConfigurationError::new(format!(
            "the package `{}` needs actus >= {needed}; this is actus {running}",
            manifest.package.name
        ))
        .at_key("package.minimum_compiler"));
    }
    Ok(())
}

/// `repository`, when the manifest names one, is exactly
/// `https://github.com/<account>/<repository>`: the account follows the GitHub
/// user-name rule, the repository is ASCII letters, digits, `.`, `_` and `-`
/// (not `.` or `..`), and there is no trailing slash, `.git` suffix, query or
/// fragment (`E1800`, at the value).
///
/// REQ-PKG-0073
pub(super) fn validate_repository(manifest: &ActusManifest) -> Result<(), ConfigurationError> {
    let Some(text) = manifest.package.repository.as_deref() else { return Ok(()) };
    if is_repository_url(text) {
        return Ok(());
    }
    Err(ConfigurationError::new(format!(
        "`repository` is `{text}`, but it must be exactly `{FORM}`: an account of ASCII letters, digits and single hyphens (at most 39 characters), a repository of ASCII letters, digits, `.`, `_` and `-`, and no trailing `/`, `.git`, query or fragment"
    ))
    .at_key("package.repository"))
}

/// The longest `description`, in characters.
const DESCRIPTION_LIMIT: usize = 200;

/// `description`, when the manifest has one, is 1 to 200 characters on one line
/// without control characters (`E1800`, at the value).
///
/// REQ-PKG-0082
pub(super) fn validate_description(manifest: &ActusManifest) -> Result<(), ConfigurationError> {
    let Some(text) = manifest.package.description.as_deref() else { return Ok(()) };
    let length = text.chars().count();
    let problem = if length == 0 {
        "it is empty"
    } else if length > DESCRIPTION_LIMIT {
        "it is longer than 200 characters"
    } else if text.chars().any(char::is_control) {
        "it holds a control character or a line break"
    } else {
        return Ok(());
    };
    Err(ConfigurationError::new(format!(
        "`description` must be one line of 1 to {DESCRIPTION_LIMIT} characters without control characters, but {problem}"
    ))
    .at_key("package.description"))
}

fn is_repository_url(text: &str) -> bool {
    let Some((account, repository)) = text.strip_prefix(PREFIX).and_then(|r| r.split_once('/'))
    else {
        return false;
    };
    is_account(account) && is_repository_name(repository)
}

fn is_account(account: &str) -> bool {
    !account.is_empty()
        && account.len() <= 39
        && !account.starts_with('-')
        && !account.ends_with('-')
        && !account.contains("--")
        && account.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn is_repository_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.ends_with(".git")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}
