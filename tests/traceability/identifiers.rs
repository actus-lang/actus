//! Syntax of requirement and bug identifiers (ADR-0131 section 1).
//!
//! The scanners find candidate tokens loosely (anything that starts like an
//! identifier) and then validate them strictly, so a malformed identifier is
//! reported instead of being silently skipped.

/// The areas of requirement identifiers, as listed in ADR-0131 section 1.
pub const AREAS: [&str; 16] = [
    "LEX", "PARSE", "TYPE", "OWN", "VIEW", "COPY", "CLEAN", "EFF", "MOD", "DIAG", "CLI", "FMT",
    "STD", "FFI", "CG", "PKG",
];

/// Which family a valid identifier belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentifierKind {
    /// `REQ-<AREA>-<NNNN>`, defined in an ADR.
    Requirement,
    /// `BUG-<NNNN>`, a number of the bug sheet; only its format is checked.
    Bug,
}

/// Whether a byte can be part of an identifier token.
fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-'
}

/// Whether a byte directly before a token means it is a part of a longer word.
fn continues_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

/// Returns every token of `text` that starts with `REQ-` or `BUG-`, with the
/// byte offset where it starts. A token is the longest run of ASCII letters,
/// digits and hyphens; a prefix inside a longer word is not a token.
pub fn candidates(text: &str) -> Vec<(usize, &str)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let starts = bytes[index..].starts_with(b"REQ-") || bytes[index..].starts_with(b"BUG-");
        if starts && (index == 0 || !continues_word(bytes[index - 1])) {
            let end = bytes[index..]
                .iter()
                .position(|byte| !is_token_byte(*byte))
                .map_or(bytes.len(), |length| index + length);
            found.push((index, &text[index..end]));
            index = end;
        } else {
            index += 1;
        }
    }
    found
}

/// Validates a token strictly and says which kind of identifier it is, or why
/// it is malformed.
pub fn validate(token: &str) -> Result<IdentifierKind, String> {
    if let Some(rest) = token.strip_prefix("BUG-") {
        return if is_four_digits(rest) {
            Ok(IdentifierKind::Bug)
        } else {
            Err(format!("malformed bug identifier `{token}`: expected BUG-<NNNN> with four digits"))
        };
    }
    let rest = token.strip_prefix("REQ-").unwrap_or(token);
    let malformed = || {
        format!(
            "malformed requirement identifier `{token}`: expected REQ-<AREA>-<NNNN> with four digits"
        )
    };
    let (area, number) = rest.split_once('-').ok_or_else(malformed)?;
    if !is_four_digits(number) {
        return Err(malformed());
    }
    if !AREAS.contains(&area) {
        return Err(format!("unknown requirement area `{area}` in `{token}`"));
    }
    if number == "0000" {
        return Err(format!("`{token}` is invalid: numbers of an area start at 0001"));
    }
    Ok(IdentifierKind::Requirement)
}

/// Whether `text` is exactly four ASCII digits.
fn is_four_digits(text: &str) -> bool {
    text.len() == 4 && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Splits a valid requirement identifier into its area and number.
pub fn split_requirement(identifier: &str) -> (&str, u32) {
    let rest = identifier.strip_prefix("REQ-").unwrap_or(identifier);
    let (area, number) = rest.split_once('-').unwrap_or((rest, "0"));
    (area, number.parse().unwrap_or(0))
}

/// Parses text that holds only identifiers separated by commas, such as
/// `REQ-OWN-0001, BUG-0143`. Returns the tokens, or `None` when anything else
/// is in the text, or when it is empty. The tokens are not validated.
pub fn only_identifiers(text: &str) -> Option<Vec<&str>> {
    let mut tokens = Vec::new();
    for part in text.split(',') {
        let part = part.trim();
        let candidate = part.starts_with("REQ-") || part.starts_with("BUG-");
        if !candidate || !part.bytes().all(is_token_byte) {
            return None;
        }
        tokens.push(part);
    }
    Some(tokens)
}
