use crate::lexer::{SourceSpan, TokenKind};

use super::source_tokens::FileTokens;
use super::suggestion::{SuggestedEdit, SuggestedFix, SuggestionApplicability};

/// The fix that removes the case arm whose pattern starts at `pattern`.
///
/// Removing code needs a look, so the fix is `Review`. When the arm starts its
/// own line and nothing but a comment follows it, the edit takes the whole
/// line including its line break, so a comment on the line before stays and
/// the cases stay formatted. Otherwise it takes everything from the end of the
/// token before the arm through the arm's trailing comma.
pub(super) fn remove_arm(
    pattern: SourceSpan,
    source: &str,
    tokens: &FileTokens,
    title: &str,
) -> Option<SuggestedFix> {
    let first = tokens.starting_at(pattern.start)?;
    let end = arm_end(tokens, first)?;
    let start = tokens.local_span(first)?.start;
    let removal = whole_line(source, start, end).or_else(|| {
        let before = tokens.local_span(first.checked_sub(1)?)?.end;
        Some(before..end)
    })?;
    let base = tokens.base();
    Some(SuggestedFix {
        title: title.to_owned(),
        applicability: SuggestionApplicability::Review,
        edits: vec![SuggestedEdit {
            span: SourceSpan::new(removal.start + base, removal.end + base),
            replacement: String::new(),
        }],
    })
}

/// The offset in the source text just after the arm that starts at token
/// `first`, including its trailing comma when it has one. `None` when the
/// tokens are not an arm, such as the field of a payload pattern.
fn arm_end(tokens: &FileTokens, first: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut after_arrow = false;
    for index in first.. {
        match tokens.kind(index)? {
            TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => depth += 1,
            TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                if depth == 0 {
                    // The case's own `}`: the arm had no trailing comma.
                    return after_arrow
                        .then(|| tokens.local_span(index - 1))
                        .flatten()
                        .map(|s| s.end);
                }
                depth -= 1;
            }
            TokenKind::FatArrow if depth == 0 => after_arrow = true,
            TokenKind::Comma if depth == 0 && after_arrow => {
                return tokens.local_span(index).map(|span| span.end);
            }
            TokenKind::Eof => return None,
            _ => {}
        }
    }
    None
}

/// The range of the whole line(s) of the arm, with the line break, when the
/// arm is the only thing on its line apart from a comment after it.
fn whole_line(source: &str, arm_start: usize, arm_end: usize) -> Option<std::ops::Range<usize>> {
    let line_start = source[..arm_start].rfind('\n').map_or(0, |newline| newline + 1);
    if !source[line_start..arm_start].trim().is_empty() {
        return None;
    }
    let rest = &source[arm_end..];
    let line_length = rest.find('\n').unwrap_or(rest.len());
    let trailing = rest[..line_length].trim();
    if !trailing.is_empty() && !trailing.starts_with('#') {
        return None;
    }
    let end = (arm_end + line_length + 1).min(source.len());
    Some(line_start..end)
}
