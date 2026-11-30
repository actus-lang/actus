//! Reads test and code citations from one Actus source file (ADR-0131
//! sections 4 and 5).
//!
//! An Actus citation lives only in a `"""` docstring. A docstring that
//! precedes a `meta test` verb cites rules on `requirement:` and `bug:`
//! lines; every other docstring cites rules by mentioning them. An
//! identifier in a `#` comment is reported.

use crate::identifiers;
use crate::records::{CitationScan, TestCitation, Violation};

const DOCSTRING_QUOTES: &str = "\"\"\"";

/// A docstring: its text lines with their numbers, and the line where it ends.
struct Docstring {
    lines: Vec<(usize, String)>,
    end_line: usize,
}

/// Returns the part of `line` that follows the first `#` outside a string
/// literal, when the line has a comment.
fn comment_of(line: &str) -> Option<&str> {
    let mut in_string = false;
    let mut escaped = false;
    for (index, character) in line.char_indices() {
        if in_string {
            match character {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
        } else if character == '"' {
            in_string = true;
        } else if character == '#' {
            return Some(&line[index + 1..]);
        }
    }
    None
}

/// Scans the text of one Actus file.
pub fn scan_actus(path: &str, text: &str) -> CitationScan {
    let mut scan = CitationScan::default();
    let lines: Vec<&str> = text.lines().collect();
    let mut index = 0;
    while index < lines.len() {
        if lines[index].trim_start().starts_with(DOCSTRING_QUOTES) {
            let docstring = read_docstring(&lines, index);
            index = docstring.end_line;
            resolve_docstring(&mut scan, path, &lines, &docstring);
        } else {
            if let Some(comment) = comment_of(lines[index]) {
                scan.reject_in_plain_comment(path, index + 1, comment, "`#` comment");
            }
            index += 1;
        }
    }
    scan
}

/// Reads the docstring that opens on line `start` (zero-based). The text
/// before the opening quotes and after the closing quotes is dropped.
fn read_docstring(lines: &[&str], start: usize) -> Docstring {
    let mut collected = Vec::new();
    let mut index = start;
    let mut first = true;
    while index < lines.len() {
        let mut content = lines[index];
        if first {
            let opening = content.find(DOCSTRING_QUOTES).unwrap_or(0);
            content = &content[opening + DOCSTRING_QUOTES.len()..];
            first = false;
        }
        if let Some(closing) = content.find(DOCSTRING_QUOTES) {
            collected.push((index + 1, content[..closing].trim().to_owned()));
            return Docstring { lines: collected, end_line: index + 1 };
        }
        collected.push((index + 1, content.trim().to_owned()));
        index += 1;
    }
    Docstring { lines: collected, end_line: index }
}

/// Finds the declaration after a docstring: whether a `meta test` line sits
/// between them and the name of the verb.
fn following_test(lines: &[&str], end_line: usize) -> Option<(usize, String)> {
    let mut is_test = false;
    for (offset, line) in lines.iter().enumerate().skip(end_line) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with("meta ") {
            is_test |= trimmed == "meta test";
            continue;
        }
        let after_verb = trimmed.split_once("verb ")?.1.trim_start();
        let length = after_verb
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
        return is_test.then(|| (offset + 1, after_verb[..length].to_owned()));
    }
    None
}

/// Reads a docstring as the citations of a test or of ordinary code.
fn resolve_docstring(scan: &mut CitationScan, path: &str, lines: &[&str], docstring: &Docstring) {
    match following_test(lines, docstring.end_line) {
        None => {
            for (number, text) in &docstring.lines {
                scan.cite_in_code(path, *number, text);
            }
        }
        Some((line, name)) => {
            let mut cited = Vec::new();
            for (number, text) in &docstring.lines {
                cited.extend(read_test_docstring_line(scan, path, *number, text));
            }
            cited.sort();
            cited.dedup();
            for identifier in cited {
                scan.tests.push(TestCitation {
                    identifier,
                    path: path.to_owned(),
                    line,
                    name: name.clone(),
                    skipped: false,
                });
            }
        }
    }
}

/// Reads one docstring line of a `meta test` verb. Returns the requirements
/// it cites.
fn read_test_docstring_line(
    scan: &mut CitationScan,
    path: &str,
    line: usize,
    text: &str,
) -> Vec<String> {
    if identifiers::candidates(text).is_empty() {
        return Vec::new();
    }
    let (prefix, list) = if let Some(list) = text.strip_prefix("requirement:") {
        ("REQ-", list)
    } else if let Some(list) = text.strip_prefix("bug:") {
        ("BUG-", list)
    } else {
        let message = if identifiers::only_identifiers(text).is_some() {
            "a line of bare identifiers is the Rust form; cite on a `requirement:` or `bug:` line"
        } else {
            "a test docstring cites rules only on `requirement:` and `bug:` lines"
        };
        scan.violations.push(Violation::new(path, line, message));
        return Vec::new();
    };
    match identifiers::only_identifiers(list)
        .filter(|tokens| tokens.iter().all(|token| token.starts_with(prefix)))
    {
        Some(tokens) => {
            tokens.into_iter().filter_map(|token| scan.accept(path, line, token)).collect()
        }
        None => {
            let message =
                format!("this line lists only `{prefix}` identifiers separated by commas");
            scan.violations.push(Violation::new(path, line, message));
            Vec::new()
        }
    }
}
