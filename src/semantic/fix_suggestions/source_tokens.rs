use crate::lexer::{SourceSpan, Token, TokenKind, scan};

/// The tokens of one file, found again from its text, with the number that
/// turns their offsets into the offsets of the errors of the file.
pub(super) struct FileTokens {
    tokens: Vec<Token>,
    base: usize,
}

impl FileTokens {
    /// Scans `source`; `None` when it does not scan, which cannot be the case
    /// for a file that reached semantic analysis.
    pub(super) fn scan(source: &str, base: usize) -> Option<Self> {
        let (tokens, errors) = scan(source);
        errors.is_empty().then_some(Self { tokens, base })
    }

    /// The number that turns an offset in the source text into an error offset.
    pub(super) const fn base(&self) -> usize {
        self.base
    }

    /// The index of the token that starts at the error offset `offset`.
    pub(super) fn starting_at(&self, offset: usize) -> Option<usize> {
        let local = offset.checked_sub(self.base)?;
        self.tokens.iter().position(|token| token.span.start == local)
    }

    /// The index of the token that ends at the error offset `offset`.
    pub(super) fn ending_at(&self, offset: usize) -> Option<usize> {
        let local = offset.checked_sub(self.base)?;
        self.tokens.iter().position(|token| token.span.end == local && token.span.end > 0)
    }

    pub(super) fn kind(&self, index: usize) -> Option<&TokenKind> {
        self.tokens.get(index).map(|token| &token.kind)
    }

    /// The text of the identifier at `index`, when it is one.
    pub(super) fn identifier(&self, index: usize) -> Option<&str> {
        match self.kind(index)? {
            TokenKind::Identifier(name) => Some(name),
            _ => None,
        }
    }

    /// The span of token `index` in the offsets of the errors.
    pub(super) fn span(&self, index: usize) -> Option<SourceSpan> {
        let span = self.tokens.get(index)?.span;
        Some(SourceSpan::new(span.start + self.base, span.end + self.base))
    }

    /// The span of token `index` in the offsets of the source text.
    pub(super) fn local_span(&self, index: usize) -> Option<SourceSpan> {
        self.tokens.get(index).map(|token| token.span)
    }

    /// The index of the delimiter that opens the group token `index` is in.
    pub(super) fn enclosing_open(&self, index: usize) -> Option<usize> {
        let mut depth = 0usize;
        for candidate in (0..index).rev() {
            match self.kind(candidate)? {
                TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                    depth += 1;
                }
                TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => {
                    if depth == 0 {
                        return Some(candidate);
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
        None
    }

    /// The index of the delimiter that closes the group opened at `open`, or
    /// `None` when the group is not closed.
    pub(super) fn closing_of(&self, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        for index in open + 1..self.tokens.len() {
            match self.kind(index)? {
                TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => depth += 1,
                TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                    if depth == 0 {
                        return Some(index);
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
        None
    }

    /// The number of tokens of the file.
    pub(super) const fn len(&self) -> usize {
        self.tokens.len()
    }

    /// The names written as `name:` directly inside the group opened at
    /// `open`: the argument names of a call or the fields of a struct literal.
    pub(super) fn named_entries(&self, open: usize) -> Vec<&str> {
        let mut names = Vec::new();
        let mut depth = 0usize;
        for index in open + 1..self.tokens.len() {
            match self.kind(index) {
                Some(TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace) => {
                    depth += 1
                }
                Some(TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace) => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                Some(TokenKind::Identifier(name)) if depth == 0 => {
                    let after_separator = matches!(
                        self.kind(index - 1),
                        Some(TokenKind::Comma | TokenKind::LeftParen | TokenKind::LeftBrace)
                    );
                    if after_separator && self.kind(index + 1) == Some(&TokenKind::Colon) {
                        names.push(name.as_str());
                    }
                }
                None | Some(_) => {}
            }
        }
        names
    }
}
