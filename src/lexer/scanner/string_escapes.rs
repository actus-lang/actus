//! Escape sequences inside a string literal (ADR-0137).

use super::{LexError, LexErrorKind, Scanner};

impl Scanner<'_> {
    /// Reads one escape sequence that starts at the backslash under the
    /// cursor and appends the character it names to `value`.
    ///
    /// Returns `false` when the backslash is the last character of the line or
    /// of the file: the string literal is then unterminated and the caller
    /// reports that, not an invalid escape. Any other escape that is not valid
    /// is reported as `E0028` with a span over the escape sequence only, and
    /// scanning of the literal goes on after it.
    ///
    /// A NUL (`\0` or `\u{0}`) is reported with its own message under the same
    /// code, because a `String` is NUL-terminated and cannot hold one.
    ///
    /// REQ-LEX-0001, REQ-LEX-0002, REQ-LEX-0003, REQ-LEX-0008
    pub(super) fn scan_escape(&mut self, value: &mut String) -> bool {
        let escape_start = self.cursor;
        self.advance();
        let Some(kind) = self.peek() else { return false };
        if matches!(kind, '\n' | '\r') {
            return false;
        }
        self.advance();
        let decoded = match kind {
            'n' => Some('\n'),
            't' => Some('\t'),
            'r' => Some('\r'),
            '0' => Some('\0'),
            '\\' | '"' => Some(kind),
            'u' => self.scan_unicode_escape(),
            _ => None,
        };
        match decoded {
            Some('\0') => {
                let written = self.source[escape_start..self.cursor].to_owned();
                self.errors.push(LexError::new(
                    LexErrorKind::NulStringEscape(written),
                    self.span(escape_start),
                ));
            }
            Some(character) => value.push(character),
            None => {
                let written = self.source[escape_start..self.cursor].to_owned();
                self.errors.push(LexError::new(
                    LexErrorKind::InvalidStringEscape(written),
                    self.span(escape_start),
                ));
            }
        }
        true
    }

    /// Reads `{H...}` after `\u` and returns the Unicode scalar value it
    /// names. The cursor stops after the closing brace, or before the first
    /// character that cannot continue the escape: the closing quote or the end
    /// of the line.
    ///
    /// REQ-LEX-0002
    fn scan_unicode_escape(&mut self) -> Option<char> {
        if !self.match_character('{') {
            return None;
        }
        let source = self.source;
        let digits_start = self.cursor;
        while self.peek().is_some_and(|character| !matches!(character, '}' | '"' | '\n' | '\r')) {
            self.advance();
        }
        let digits = &source[digits_start..self.cursor];
        if !self.match_character('}') {
            return None;
        }
        unicode_scalar(digits)
    }
}

/// The Unicode scalar value that 1 to 6 hexadecimal digits name; surrogates
/// and values above U+10FFFF name none.
fn unicode_scalar(digits: &str) -> Option<char> {
    if digits.is_empty()
        || digits.len() > 6
        || !digits.bytes().all(|digit| digit.is_ascii_hexdigit())
    {
        return None;
    }
    char::from_u32(u32::from_str_radix(digits, 16).ok()?)
}
