//! Edits of `Actus.toml` text for `actus lock --upgrade`, `actus add` and
//! `actus vendor` (ADR-0139 rules R8 and R10).
//!
//! The file is edited as text: a value is replaced at the byte range the TOML
//! parser reports for it, and a new line is inserted after the last line of its
//! table. Every other byte of the file, comments and layout included, stays as
//! it was.

use std::collections::BTreeMap;

use serde::Deserialize;
use toml::Spanned;

use crate::configuration::ConfigurationError;

#[derive(Deserialize)]
struct Document {
    #[serde(default)]
    dependencies: BTreeMap<String, Dependency>,
    vendor: Option<Spanned<toml::Table>>,
}

#[derive(Deserialize)]
struct Dependency {
    version: Option<Spanned<String>>,
}

fn parse(text: &str) -> Result<Document, ConfigurationError> {
    toml::from_str(text).map_err(|error| {
        ConfigurationError::new(format!("cannot read the manifest: {}", error.message()))
    })
}

/// `text` with the `version` of the dependency `local_name` replaced by
/// `version`.
///
/// REQ-PKG-0041
pub(crate) fn set_dependency_version(
    text: &str,
    local_name: &str,
    version: &str,
) -> Result<String, ConfigurationError> {
    let document = parse(text)?;
    let span = document
        .dependencies
        .get(local_name)
        .and_then(|dependency| dependency.version.as_ref())
        .map(Spanned::span)
        .ok_or_else(|| {
            ConfigurationError::new(format!("dependency `{local_name}` has no `version` to change"))
        })?;
    Ok(format!("{}\"{version}\"{}", &text[..span.start], &text[span.end..]))
}

/// `text` with `line` added to the `[dependencies]` table, which is created at
/// the end when the manifest has none. A key that exists is an error.
///
/// REQ-PKG-0042
pub(crate) fn add_dependency_line(
    text: &str,
    local_name: &str,
    line: &str,
) -> Result<String, ConfigurationError> {
    let document = parse(text)?;
    if document.dependencies.contains_key(local_name) {
        return Err(ConfigurationError::new(format!(
            "the manifest already has a dependency `{local_name}`"
        )));
    }
    match table_end(text, "dependencies") {
        Some(at) => Ok(insert_line(text, at, line)),
        None if document.dependencies.is_empty() => {
            Ok(format!("{}\n[dependencies]\n{line}\n", with_final_newline(text)))
        }
        None => Err(ConfigurationError::new(
            "the dependencies are written in a form this command does not edit; add the line to Actus.toml by hand",
        )),
    }
}

/// `text` with a `[vendor]` table naming `directory`, unless it already names
/// it; another directory is an error.
///
/// REQ-PKG-0044
pub(crate) fn set_vendor_directory(
    text: &str,
    directory: &str,
) -> Result<String, ConfigurationError> {
    let document = parse(text)?;
    if let Some(vendor) = document.vendor {
        let named = vendor.get_ref().get("directory").and_then(toml::Value::as_str);
        return if named == Some(directory) {
            Ok(text.to_owned())
        } else {
            Err(ConfigurationError::new(format!(
                "the manifest names the vendor directory `{}`, not `{directory}`",
                named.unwrap_or_default()
            )))
        };
    }
    Ok(format!("{}\n[vendor]\ndirectory = \"{directory}\"\n", with_final_newline(text)))
}

fn with_final_newline(text: &str) -> String {
    if text.is_empty() || text.ends_with('\n') { text.to_owned() } else { format!("{text}\n") }
}

/// The byte offset after the last line of the table `[name]`: its header, or
/// the last line of it that is not blank. `None` when the table has no header.
fn table_end(text: &str, name: &str) -> Option<usize> {
    let mut offset = 0;
    let mut in_table = false;
    let mut end = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_table = trimmed
                .split('#')
                .next()
                .is_some_and(|header| header.trim() == format!("[{name}]"));
            if in_table {
                end = Some(offset + line.len());
            }
        } else if in_table && !trimmed.is_empty() {
            end = Some(offset + line.len());
        }
        offset += line.len();
    }
    end
}

fn insert_line(text: &str, at: usize, line: &str) -> String {
    let (before, after) = text.split_at(at);
    let separator = if before.ends_with('\n') { "" } else { "\n" };
    format!("{before}{separator}{line}\n{after}")
}
