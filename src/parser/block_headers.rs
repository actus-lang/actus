//! The `{` after an expression: the fields of a struct literal, or the block
//! of the `if`, the `for` or the `case` that the expression heads (ADR-0052).

use crate::ast::Expr;
use crate::lexer::TokenKind;

use super::{ParseError, Parser};

impl Parser {
    /// Whether the token at `brace` is the `{` of a struct literal's fields
    /// and not the `{` of a block. The braces of a block that follows its
    /// header are empty only when the block is.
    /// REQ-PARSE-0005
    pub(super) fn struct_literal_follows(&self, brace: usize) -> bool {
        let kind = |offset: usize| self.tokens.get(brace + offset).map(|token| &token.kind);
        if !matches!(kind(0), Some(TokenKind::LeftBrace)) {
            return false;
        }
        match kind(1) {
            Some(TokenKind::RightBrace) => !self.ends_block_header(),
            Some(TokenKind::Identifier(_)) => matches!(kind(2), Some(TokenKind::Colon)),
            _ => false,
        }
    }

    /// Whether the header of an `if`, a `for` or a `case` can end at the
    /// cursor: no bracket that the header opened is still open.
    fn ends_block_header(&self) -> bool {
        let Some(start) = self.block_header else { return false };
        let depth =
            self.tokens[start..self.cursor].iter().fold(0i32, |depth, token| match token.kind {
                TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => depth + 1,
                TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                    depth - 1
                }
                _ => depth,
            });
        depth == 0
    }

    /// Parses the expression after which the block of an `if`, a `for` or a
    /// `case` begins.
    pub(super) fn parse_header_expression(&mut self) -> Result<Expr, ParseError> {
        let outer = self.block_header.replace(self.cursor);
        let expression = self.parse_expression();
        self.block_header = outer;
        expression
    }
}
