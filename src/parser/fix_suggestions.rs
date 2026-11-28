use crate::lexer::{TokenKind, scan};

use super::{ParseError, ParseErrorKind};

/// A token the parser expected and the source lacks, with the place to put it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct MissingTokenFix {
    /// The offset where the token goes: the end of the token before the one
    /// the parser did not expect, in the offsets of `error`.
    pub(crate) insertion_point: usize,
    /// The one token the parser expected, such as `;`.
    pub(crate) token: &'static str,
}

/// The fix for an unexpected token, when the parser expected exactly one of
/// `;`, `)`, `]`, `}` or `,`, and something else was found.
///
/// `source` is the text of the file the error is in, and `base` is the number
/// that turns an offset in `source` into an offset of `error` (0 when the
/// error was made from `source` alone, the file's base in the source map
/// otherwise). The insertion point is found by scanning `source` for the last
/// token that ends before the unexpected one, so it follows the previous token
/// rather than the unexpected one. The function reads nothing but its
/// arguments.
pub(crate) fn missing_token_fix(
    error: &ParseError,
    source: &str,
    base: usize,
) -> Option<MissingTokenFix> {
    let ParseErrorKind::UnexpectedToken { expected, found } = &error.kind else { return None };
    let token = single_expected_token(expected)?;
    if *found == TokenKind::Eof {
        return None;
    }
    let unexpected_start = error.span.start.checked_sub(base)?;
    let (tokens, errors) = scan(source);
    if !errors.is_empty() {
        return None;
    }
    let previous = tokens
        .iter()
        .filter(|candidate| candidate.kind != TokenKind::Eof)
        .filter(|candidate| candidate.span.end <= unexpected_start)
        .map(|candidate| candidate.span)
        .next_back()?;
    Some(MissingTokenFix { insertion_point: previous.end + base, token })
}

/// The one token that `expected` names, when it names exactly one of the
/// tokens a person forgets.
fn single_expected_token(expected: &str) -> Option<&'static str> {
    ["`;`", "`)`", "`]`", "`}`", "`,`"]
        .into_iter()
        .find(|token| *token == expected)
        .map(|token| &token[1..token.len() - 1])
}
