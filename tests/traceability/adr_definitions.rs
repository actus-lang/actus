//! Reads requirement definitions and references from one ADR (ADR-0131
//! sections 2 and 3).
//!
//! A definition is a bracketed identifier at the start of a paragraph or of
//! a list item. Fenced code blocks and inline code spans are ignored, so an
//! ADR can show examples.

use crate::identifiers::{self, IdentifierKind};
use crate::records::{Definition, Reference, Violation};

/// What one ADR defines, mentions and gets wrong.
#[derive(Debug, Default)]
pub struct AdrScan {
    /// Definitions, in file order.
    pub definitions: Vec<Definition>,
    /// Unbracketed mentions of requirements outside code.
    pub references: Vec<Reference>,
    /// Malformed or misplaced identifiers.
    pub violations: Vec<Violation>,
}

/// Replaces the content of inline code spans (and the backticks) with spaces,
/// keeping every byte offset of the rest of the line.
fn mask_code_spans(line: &str) -> String {
    let mut bytes = line.as_bytes().to_vec();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'`' {
            index += 1;
            continue;
        }
        let opening = bytes[index..].iter().take_while(|byte| **byte == b'`').count();
        let closing = find_backtick_run(&bytes, index + opening, opening);
        match closing {
            Some(end) => {
                bytes[index..end + opening].fill(b' ');
                index = end + opening;
            }
            None => index += opening,
        }
    }
    String::from_utf8(bytes).unwrap_or_default()
}

/// Finds the start of the next run of exactly `length` backticks at or after
/// `from`.
fn find_backtick_run(bytes: &[u8], from: usize, length: usize) -> Option<usize> {
    let mut index = from;
    while index < bytes.len() {
        if bytes[index] == b'`' {
            let run = bytes[index..].iter().take_while(|byte| **byte == b'`').count();
            if run == length {
                return Some(index);
            }
            index += run;
        } else {
            index += 1;
        }
    }
    None
}

/// Returns the length of the list marker (`- `, `* `, `1. `) with the
/// indentation before it, or `None` when the line is not a list item.
fn list_marker_length(line: &str) -> Option<usize> {
    let content = line.trim_start();
    let indent = line.len() - content.len();
    let digits = content.bytes().take_while(u8::is_ascii_digit).count();
    if content.starts_with("- ") || content.starts_with("* ") {
        Some(indent + 2)
    } else if digits > 0 && content[digits..].starts_with(". ") {
        Some(indent + digits + 2)
    } else {
        None
    }
}

/// A parsed definition bracket: the identifier, the retirement and how many
/// bytes the bracket and the space after it take.
struct Bracket {
    identifier: String,
    retired_by: Option<String>,
    length: usize,
}

/// Whether `text` names an ADR (`ADR-NNNN`) or a commit (7 to 40 hex digits).
fn is_retirement_target(text: &str) -> bool {
    let adr = text
        .strip_prefix("ADR-")
        .is_some_and(|rest| rest.len() == 4 && rest.bytes().all(|b| b.is_ascii_digit()));
    let commit = (7..=40).contains(&text.len())
        && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    adr || commit
}

/// Parses a definition bracket at the start of `text`, or says why it is
/// malformed. `text` starts with `[REQ-`.
fn parse_bracket(text: &str) -> Result<Bracket, (String, usize)> {
    let Some(close) = text.find(']') else {
        return Err(("a definition bracket is not closed".to_owned(), text.len()));
    };
    let length = close + 1;
    let inner = &text[1..close];
    let (identifier, retired_by) = match inner.split_once(", retired by ") {
        Some((identifier, target)) => (identifier, Some(target)),
        None => (inner, None),
    };
    if let Err(message) = identifiers::validate(identifier) {
        return Err((message, length));
    }
    if retired_by.is_some_and(|target| !is_retirement_target(target)) {
        return Err((
            format!("malformed retirement in `{inner}`: name an ADR-NNNN or a commit hash"),
            length,
        ));
    }
    if !text[length..].starts_with(' ') {
        return Err((format!("`[{inner}]` must be followed by a space and the rule"), length));
    }
    Ok(Bracket {
        identifier: identifier.to_owned(),
        retired_by: retired_by.map(str::to_owned),
        length: length + 1,
    })
}

/// Scans the text of one ADR.
pub fn scan_adr(path: &str, text: &str) -> AdrScan {
    let mut scan = AdrScan::default();
    let mut in_fence = false;
    let mut after_break = true;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            after_break = true;
        } else if !in_fence {
            scan_line(&mut scan, path, index + 1, line, after_break);
            after_break = trimmed.is_empty() || trimmed.starts_with('#');
        }
    }
    scan
}

/// Scans one line outside code fences. `after_break` says whether the line
/// follows a blank line, a heading, a code fence or the start of the file.
///
/// A definition starts a paragraph (a line after such a break) or a list item
/// (right after its marker), ADR-0131 section 2. A definition bracket at the
/// start of any other line continues a paragraph and is reported.
fn scan_line(scan: &mut AdrScan, path: &str, line: usize, text: &str, after_break: bool) {
    let mut masked = mask_code_spans(text);
    let list_marker = list_marker_length(&masked);
    let offset = list_marker.unwrap_or(masked.len() - masked.trim_start().len());
    let starts_block = after_break || list_marker.is_some();
    if masked[offset..].starts_with("[REQ-") && !starts_block {
        let length = masked[offset..].find(']').map_or(masked.len() - offset, |close| close + 1);
        let message = "a definition must start a paragraph or a list item".to_owned();
        scan.violations.push(Violation::new(path, line, message));
        masked.replace_range(offset..offset + length, &" ".repeat(length));
    } else if masked[offset..].starts_with("[REQ-") {
        match parse_bracket(&masked[offset..]) {
            Ok(bracket) => {
                masked.replace_range(offset..offset + bracket.length, &" ".repeat(bracket.length));
                scan.definitions.push(Definition {
                    identifier: bracket.identifier,
                    retired_by: bracket.retired_by,
                    path: path.to_owned(),
                    line,
                });
            }
            Err((message, length)) => {
                scan.violations.push(Violation::new(path, line, message));
                masked.replace_range(offset..offset + length, &" ".repeat(length));
            }
        }
    }
    scan_references(scan, path, line, &masked);
}

/// Records the unbracketed mentions in `masked` and reports bracketed ones.
fn scan_references(scan: &mut AdrScan, path: &str, line: usize, masked: &str) {
    for (start, token) in identifiers::candidates(masked) {
        if token.starts_with("BUG-") {
            continue;
        }
        if masked[..start].ends_with('[') {
            let message =
                format!("`[{token}]` is bracketed outside the start of a line or list item");
            scan.violations.push(Violation::new(path, line, message));
        } else {
            match identifiers::validate(token) {
                Err(message) => scan.violations.push(Violation::new(path, line, message)),
                Ok(IdentifierKind::Requirement) => scan.references.push(Reference {
                    identifier: token.to_owned(),
                    path: path.to_owned(),
                    line,
                }),
                Ok(IdentifierKind::Bug) => {}
            }
        }
    }
}
