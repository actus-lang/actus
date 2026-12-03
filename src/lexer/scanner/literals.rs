use super::{LexError, LexErrorKind, Scanner};
use crate::lexer::{Token, TokenKind};

impl<'source> Scanner<'source> {
    pub(super) fn scan_hex_integer(&mut self, start: usize) {
        self.advance();
        let digits_start = self.cursor;
        while self.peek().is_some_and(|character| character.is_ascii_hexdigit()) {
            self.advance();
        }
        let has_digits = self.cursor > digits_start;
        let value_end = self.cursor;
        let suffix_start = self.cursor;
        while self.peek().is_some_and(is_identifier_continue) {
            self.advance();
        }
        let tail = &self.source[suffix_start..self.cursor];
        let suffix = (!tail.is_empty() && is_integer_suffix(tail)).then(|| tail.to_owned());
        if !has_digits || (!tail.is_empty() && suffix.is_none()) {
            let text = self.source[start..self.cursor].to_owned();
            self.errors
                .push(LexError::new(LexErrorKind::InvalidHexLiteral(text), self.span(start)));
        }
        let value = self.source[start..value_end].to_owned();
        self.tokens.push(Token::new(TokenKind::Integer { value, suffix }, self.span(start)));
    }

    pub(super) fn scan_integer(&mut self, start: usize) {
        while self.peek().is_some_and(|character| character.is_ascii_digit()) {
            self.advance();
        }
        if self.peek() == Some('.')
            && self.peek_next().is_some_and(|character| character.is_ascii_digit())
        {
            self.advance();
            while self.peek().is_some_and(|character| character.is_ascii_digit()) {
                self.advance();
            }
            let value_end = self.cursor;
            let suffix = self.scan_float_suffix();
            let text = self.source[start..value_end].to_owned();
            self.tokens.push(Token::new(
                TokenKind::FloatLiteral { value: text, suffix },
                self.span(start),
            ));
            return;
        }
        let value_end = self.cursor;
        let suffix = self.scan_integer_suffix();
        let value = self.source[start..value_end].to_owned();
        self.tokens.push(Token::new(TokenKind::Integer { value, suffix }, self.span(start)));
    }

    fn scan_integer_suffix(&mut self) -> Option<String> {
        if !self.peek().is_some_and(is_identifier_continue) {
            return None;
        }
        let start = self.cursor;
        while self.peek().is_some_and(is_identifier_continue) {
            self.advance();
        }
        let suffix = self.source[start..self.cursor].to_owned();
        if !is_integer_suffix(&suffix) {
            self.errors.push(LexError::new(
                LexErrorKind::InvalidIntegerType(suffix.clone()),
                self.span(start),
            ));
        }
        Some(suffix)
    }

    fn scan_float_suffix(&mut self) -> Option<String> {
        if !self.peek().is_some_and(is_identifier_continue) {
            return None;
        }
        let start = self.cursor;
        while self.peek().is_some_and(is_identifier_continue) {
            self.advance();
        }
        let suffix = self.source[start..self.cursor].to_owned();
        if !matches!(suffix.as_str(), "f32" | "f64") {
            self.errors.push(LexError::new(
                LexErrorKind::InvalidFloatType(suffix.clone()),
                self.span(start),
            ));
        }
        Some(suffix)
    }

    /// Scans a string literal. The token carries the decoded value; the span
    /// covers the literal as written, quotes and escapes included.
    ///
    /// A NUL character written directly in the literal is reported as `E0028`
    /// over that character only and is left out of the value.
    ///
    /// REQ-LEX-0001, REQ-LEX-0005, REQ-LEX-0006, REQ-LEX-0008
    pub(super) fn scan_string(&mut self, start: usize) {
        let mut value = String::new();
        while let Some(character) = self.peek() {
            match character {
                '"' => {
                    self.advance();
                    self.tokens.push(Token::new(TokenKind::StringLiteral(value), self.span(start)));
                    return;
                }
                '\\' => {
                    if !self.scan_escape(&mut value) {
                        break;
                    }
                }
                '\n' | '\r' => break,
                '\0' => {
                    let nul_start = self.cursor;
                    self.advance();
                    self.errors.push(LexError::new(
                        LexErrorKind::NulStringCharacter,
                        self.span(nul_start),
                    ));
                }
                _ => {
                    value.push(character);
                    self.advance();
                }
            }
        }
        self.errors.push(LexError::new(LexErrorKind::UnterminatedString, self.span(start)));
    }

    /// Scans a docstring. Its content is raw text: no escape is processed.
    ///
    /// REQ-LEX-0004
    pub(super) fn scan_doc_string(&mut self, start: usize) {
        let content_start = self.cursor;
        while !self.is_at_end() {
            if self.peek() == Some('"')
                && self.peek_next() == Some('"')
                && self.source[self.cursor..].chars().nth(2) == Some('"')
            {
                let content = normalize_doc_string(&self.source[content_start..self.cursor]);
                self.advance();
                self.advance();
                self.advance();
                self.tokens.push(Token::new(TokenKind::DocString(content), self.span(start)));
                return;
            }
            self.advance();
        }
        self.errors.push(LexError::new(LexErrorKind::UnterminatedDocString, self.span(start)));
    }
}

fn is_identifier_continue(character: char) -> bool {
    character == '_' || character.is_ascii_alphanumeric()
}

fn is_integer_suffix(text: &str) -> bool {
    let Some(prefix) = text.as_bytes().first().copied() else { return false };
    if !matches!(prefix, b'u' | b'i') || text.len() == 1 {
        return false;
    }
    let Some(width) = text.get(1..).and_then(|digits| digits.parse::<u16>().ok()) else {
        return false;
    };
    (1..=128).contains(&width)
}

fn normalize_doc_string(content: &str) -> String {
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<&str> = normalized.split('\n').collect();
    while lines.first().is_some_and(|line| line.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    let indent = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.chars().take_while(|character| character.is_whitespace()).count())
        .min()
        .unwrap_or(0);
    lines.iter().map(|line| remove_indent(line, indent)).collect::<Vec<_>>().join("\n")
}

fn remove_indent(line: &str, indent: usize) -> &str {
    let mut offset = 0;
    for character in line.chars().take(indent) {
        offset += character.len_utf8();
    }
    &line[offset..]
}
