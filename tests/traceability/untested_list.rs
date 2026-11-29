//! Reads the list of rules without a test (ADR-0131 section 7).
//!
//! Every line that starts with `- ` is an entry: an identifier, a space, an
//! em dash (U+2014), a space and a non-empty reason, all on one line.

use crate::identifiers::{self, IdentifierKind};
use crate::records::Violation;

/// Where the list lives, relative to the repository root.
pub const UNTESTED_LIST_PATH: &str = "docs/roadmap/untested-requirements.md";

/// One well-formed entry of the list.
#[derive(Clone, Debug)]
pub struct UntestedEntry {
    /// The requirement that has no test yet.
    pub identifier: String,
    /// The line of the entry.
    pub line: usize,
}

/// Parses one entry line (without its `- ` prefix) into the identifier.
fn parse_entry(entry: &str) -> Result<String, String> {
    let Some((identifier, reason)) = entry.split_once(" \u{2014} ") else {
        return Err("an entry is `- REQ-AREA-NNNN \u{2014} reason` on one line".to_owned());
    };
    if reason.trim().is_empty() {
        return Err(format!("the entry for `{identifier}` has no reason"));
    }
    match identifiers::validate(identifier.trim()) {
        Ok(IdentifierKind::Requirement) => Ok(identifier.trim().to_owned()),
        Ok(IdentifierKind::Bug) => {
            Err(format!("`{identifier}` is a bug identifier; the list names requirements"))
        }
        Err(message) => Err(message),
    }
}

/// Scans the text of the list: the well-formed entries and the problems.
pub fn scan_untested_list(text: &str) -> (Vec<UntestedEntry>, Vec<Violation>) {
    let mut entries = Vec::new();
    let mut violations = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let Some(entry) = line.strip_prefix("- ") else {
            continue;
        };
        match parse_entry(entry) {
            Ok(identifier) => entries.push(UntestedEntry { identifier, line: index + 1 }),
            Err(message) => violations.push(Violation::new(UNTESTED_LIST_PATH, index + 1, message)),
        }
    }
    (entries, violations)
}
