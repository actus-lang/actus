//! The lookup of an entry by the code a person or an agent typed.
//!
//! `actus explain` and `actus mcp` answer the same question, so the rules for
//! a malformed code, a retired code and a code without an entry, and the
//! messages that name them, live here once.

use std::fmt;

use super::explanations::{CatalogEntry, catalog_entry};
use crate::diagnostics::DiagnosticCode;

/// Why a code has no entry to show.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CatalogLookupError {
    /// The text is not `E` followed by four digits.
    Malformed { code: String },
    /// The compiler no longer reports the code, and it has no entry.
    Retired { code: String },
    /// A well-formed code that has no entry.
    Missing { code: String },
}

impl fmt::Display for CatalogLookupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { code } => write!(
                formatter,
                "`{code}` is not a diagnostic code; expected `E` followed by four digits, as in `E1140`"
            ),
            Self::Retired { code } => write!(
                formatter,
                "`{code}` is a retired code: the compiler no longer reports it, and it has no entry"
            ),
            Self::Missing { code } => write!(formatter, "no entry for `{code}`"),
        }
    }
}

impl std::error::Error for CatalogLookupError {}

/// The entry for `code`, or the reason it has none.
pub fn find_catalog_entry(code: &str) -> Result<CatalogEntry, CatalogLookupError> {
    let digits = code.strip_prefix('E').unwrap_or("");
    if digits.len() != 4 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(CatalogLookupError::Malformed { code: code.to_owned() });
    }
    if let Some(entry) = catalog_entry(code) {
        return Ok(entry);
    }
    if DiagnosticCode::RETIRED.iter().any(|retired| retired.as_str() == code) {
        return Err(CatalogLookupError::Retired { code: code.to_owned() });
    }
    Err(CatalogLookupError::Missing { code: code.to_owned() })
}
