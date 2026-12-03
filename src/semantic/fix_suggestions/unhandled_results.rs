use crate::lexer::{SourceSpan, TokenKind};
use crate::semantic::UnhandledValue;

use super::source_tokens::FileTokens;
use super::suggestion::{SuggestedEdit, SuggestedFix, SuggestionApplicability};

/// REQ-TYPE-0021: the fixes of a discarded `Result` or `Option` (`E1120`). Both are `Review`: each
/// changes what the program does with the value, and the compiler cannot tell which one the
/// author meant.
///
/// - `f()?;` propagates the error to the caller. It is offered when `try_compatible` is set: the
///   enclosing verb returns a `Result` with the error type of the discarded one, the rule that
///   `?` itself uses.
/// - `drop(f());` is the explicit discard. It is offered when the discarded expression is a
///   call written as a statement, that is, when a `;` follows it.
///
/// The error spans the discarded expression. A fix is left out when the text around the
/// expression is not the statement the fix would produce.
pub(super) fn handle_or_discard(
    error_span: SourceSpan,
    value: &UnhandledValue,
    tokens: &FileTokens,
) -> Vec<SuggestedFix> {
    let mut fixes = Vec::new();
    if value.try_compatible {
        fixes.push(propagate(error_span));
    }
    let followed_by_semicolon = tokens
        .ending_at(error_span.end)
        .is_some_and(|last| tokens.kind(last + 1) == Some(&TokenKind::Semicolon));
    if value.callee.is_some() && followed_by_semicolon {
        fixes.push(discard(error_span));
    }
    fixes
}

fn propagate(error_span: SourceSpan) -> SuggestedFix {
    SuggestedFix {
        title: "propagate the error with `?`".to_owned(),
        applicability: SuggestionApplicability::Review,
        edits: vec![insertion(error_span.end, "?")],
    }
}

fn discard(error_span: SourceSpan) -> SuggestedFix {
    SuggestedFix {
        title: "discard the result explicitly with `drop(...)`".to_owned(),
        applicability: SuggestionApplicability::Review,
        edits: vec![insertion(error_span.start, "drop("), insertion(error_span.end, ")")],
    }
}

fn insertion(at: usize, text: &str) -> SuggestedEdit {
    SuggestedEdit { span: SourceSpan::new(at, at), replacement: text.to_owned() }
}
