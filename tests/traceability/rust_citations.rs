//! Reads test and code citations from one Rust source file (ADR-0131
//! sections 4 and 5).
//!
//! Only comment lines are read: a doc-comment block, the attribute lines
//! under it and the `fn` line decide whether the block belongs to a test.
//! String literals and `/* */` blocks are not looked at.

use crate::identifiers;
use crate::records::{CitationScan, TestCitation, Violation};

/// A doc-comment line: its line number and its text after the `///`.
type DocLine = (usize, String);

/// The doc block and attributes collected above the current line.
#[derive(Default)]
struct Pending {
    doc: Vec<DocLine>,
    attributes: Vec<String>,
}

/// Returns the name of the function declared on `line`, when it is one.
fn function_name(line: &str) -> Option<&str> {
    let mut rest = line;
    if let Some(after) = rest.strip_prefix("pub") {
        rest = after.trim_start();
        if rest.starts_with('(') {
            rest = rest.split_once(')')?.1.trim_start();
        }
    }
    for qualifier in ["const ", "async ", "unsafe "] {
        rest = rest.strip_prefix(qualifier).unwrap_or(rest);
    }
    let name = rest.strip_prefix("fn ")?.trim_start();
    let length =
        name.bytes().take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_').count();
    Some(&name[..length])
}

/// Scans the text of one Rust file.
pub fn scan_rust(path: &str, text: &str) -> CitationScan {
    let mut scan = CitationScan::default();
    let mut pending = Pending::default();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("//!") {
            scan.cite_in_code(path, number, rest);
        } else if let Some(rest) =
            trimmed.strip_prefix("///").filter(|_| !trimmed.starts_with("////"))
        {
            if !pending.attributes.is_empty() {
                release_as_code(&mut scan, path, &mut pending);
            }
            pending.doc.push((number, rest.trim().to_owned()));
        } else if trimmed.starts_with("//") {
            scan.reject_in_plain_comment(path, number, trimmed, "plain `//` comment");
        } else if trimmed.starts_with("#[") && !pending.doc.is_empty() {
            pending.attributes.push(trimmed.to_owned());
        } else if let Some(name) = function_name(trimmed).filter(|_| !pending.doc.is_empty()) {
            resolve_function(&mut scan, path, number, name, &mut pending);
        } else {
            release_as_code(&mut scan, path, &mut pending);
        }
    }
    release_as_code(&mut scan, path, &mut pending);
    scan
}

/// Treats the pending doc block as the documentation of ordinary code.
fn release_as_code(scan: &mut CitationScan, path: &str, pending: &mut Pending) {
    for (number, text) in pending.doc.drain(..) {
        scan.cite_in_code(path, number, &text);
    }
    pending.attributes.clear();
}

/// Decides whether the pending doc block belongs to a test or to ordinary
/// code, now that the `fn` line is known.
fn resolve_function(
    scan: &mut CitationScan,
    path: &str,
    number: usize,
    name: &str,
    pending: &mut Pending,
) {
    if !pending.attributes.iter().any(|attribute| attribute == "#[test]") {
        release_as_code(scan, path, pending);
        return;
    }
    let skipped = pending.attributes.iter().any(|attribute| attribute.starts_with("#[ignore"));
    let mut cited = Vec::new();
    for (line, text) in pending.doc.drain(..) {
        cited.extend(read_test_doc_line(scan, path, line, &text));
    }
    pending.attributes.clear();
    cited.sort();
    cited.dedup();
    for identifier in cited {
        scan.tests.push(TestCitation {
            identifier,
            path: path.to_owned(),
            line: number,
            name: name.to_owned(),
            skipped,
        });
    }
}

/// Reads one line of a test's doc block: either a citation line, a line with
/// no identifier, or a violation. Returns the requirements cited.
fn read_test_doc_line(scan: &mut CitationScan, path: &str, line: usize, text: &str) -> Vec<String> {
    if identifiers::candidates(text).is_empty() {
        return Vec::new();
    }
    if text.starts_with("requirement:") || text.starts_with("bug:") {
        let message = "`requirement:` and `bug:` lines are the Actus form; a Rust test cites a line of identifiers";
        scan.violations.push(Violation::new(path, line, message));
        return Vec::new();
    }
    let Some(tokens) = identifiers::only_identifiers(text) else {
        let message = "a citation line of a test holds only identifiers separated by commas";
        scan.violations.push(Violation::new(path, line, message));
        return Vec::new();
    };
    tokens.into_iter().filter_map(|token| scan.accept(path, line, token)).collect()
}
