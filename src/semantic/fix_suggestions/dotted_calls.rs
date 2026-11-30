use crate::lexer::{SourceSpan, TokenKind};
use crate::semantic::DottedCallRewrite;

use super::argument_role::keyword;
use super::source_tokens::FileTokens;
use super::suggestion::{SuggestedEdit, SuggestedFix, SuggestionApplicability};

/// The fix of a call written `receiver.verb(arguments)` (`E1152`,
/// REQ-DIAG-0013): `verb(label: ROLE receiver, arguments)`.
///
/// The error spans the whole call, from the first token of the receiver to the
/// closing parenthesis. The receiver keeps its text, so a receiver that holds
/// another method spelling is fixed in the next round. The fix inserts the
/// head in front of the receiver, turns `.verb(` into a comma (nothing when
/// there is no argument), and writes `name:` before an argument that was
/// written without one, because the receiver now has a name and a call does
/// not mix named and positional arguments. It is `Safe` when the declarations
/// show that the one form means what the method spelling meant.
pub(super) fn use_one_form(
    error_span: SourceSpan,
    method: &str,
    rewrite: &DottedCallRewrite,
    tokens: &FileTokens,
) -> Option<SuggestedFix> {
    let first = tokens.starting_at(error_span.start)?;
    let close = tokens.ending_at(error_span.end)?;
    let open = tokens.enclosing_open(close)?;
    let dot = open.checked_sub(2)?;
    if tokens.kind(close)? != &TokenKind::RightParen
        || tokens.kind(open)? != &TokenKind::LeftParen
        || tokens.kind(dot)? != &TokenKind::Dot
        || tokens.identifier(open - 1)? != method
    {
        return None;
    }
    let role = rewrite.role.as_ref().map(|role| format!("{} ", keyword(role)));
    let head = format!("{method}({}: {}", rewrite.receiver_label, role.unwrap_or_default());
    let at = tokens.span(first)?.start;
    let mut edits = vec![SuggestedEdit { span: SourceSpan::new(at, at), replacement: head }];
    let starts = argument_starts(tokens, open, close);
    let separator = if starts.is_empty() { "" } else { ", " };
    let dotted = SourceSpan::new(tokens.span(dot)?.start, tokens.span(open)?.end);
    edits.push(SuggestedEdit { span: dotted, replacement: separator.to_owned() });
    edits.extend(argument_labels(tokens, &starts, rewrite)?);
    let applicability =
        if rewrite.safe { SuggestionApplicability::Safe } else { SuggestionApplicability::Review };
    Some(SuggestedFix {
        title: format!("write the call as `{method}({}: ...)`", rewrite.receiver_label),
        applicability,
        edits,
    })
}

/// The index of the first token of every argument between the parentheses at
/// `open` and `close`.
fn argument_starts(tokens: &FileTokens, open: usize, close: usize) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut depth = 0usize;
    let mut at_start = true;
    for index in open + 1..close {
        match tokens.kind(index) {
            Some(TokenKind::Comma) if depth == 0 => {
                at_start = true;
                continue;
            }
            Some(TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace) => {
                depth += 1;
            }
            Some(TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace) => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        if at_start {
            starts.push(index);
            at_start = false;
        }
    }
    starts
}

/// The insertions that name every argument that was written without a name,
/// after the receiver's parameter, in the order of the signature. `None` when
/// the call has more arguments than the signature has parameters.
fn argument_labels(
    tokens: &FileTokens,
    starts: &[usize],
    rewrite: &DottedCallRewrite,
) -> Option<Vec<SuggestedEdit>> {
    let mut edits = Vec::new();
    for (position, start) in starts.iter().enumerate() {
        let named = tokens.identifier(*start).is_some()
            && tokens.kind(start + 1) == Some(&TokenKind::Colon);
        if named {
            continue;
        }
        let name = rewrite.parameters.get(position)?;
        let at = tokens.span(*start)?.start;
        edits.push(SuggestedEdit {
            span: SourceSpan::new(at, at),
            replacement: format!("{name}: "),
        });
    }
    Some(edits)
}
