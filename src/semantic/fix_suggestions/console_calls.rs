use crate::lexer::SourceSpan;
use crate::semantic::ConsoleFormRewrite;

use super::source_tokens::FileTokens;
use super::suggestion::{SuggestedEdit, SuggestedFix, SuggestionApplicability};

/// The fix of a console call that the one console API replaces (`E1154`,
/// REQ-STD-0005, REQ-STD-0006): the call is written with the console intrinsic
/// and the label of the new form, and keeps its other arguments.
///
/// The error spans the whole call. The fix replaces the callee, with its path
/// when it has one, by the name of the intrinsic. When the new form has another
/// label than the one written, it replaces that label, or writes it in front of
/// an argument that was written without one. It is `Safe` when the analyzer
/// found that the call is a statement that drops its value, or when the call is
/// an intrinsic (REQ-STD-0005); a call whose `Result` is used is `Review`.
pub(super) fn use_console_form(
    error_span: SourceSpan,
    rewrite: &ConsoleFormRewrite,
    tokens: &FileTokens,
) -> Option<SuggestedFix> {
    let first = tokens.starting_at(error_span.start)?;
    let close = tokens.ending_at(error_span.end)?;
    let open = tokens.enclosing_open(close)?;
    tokens.identifier(first)?;
    if first >= open || tokens.identifier(open - 1).is_none() {
        return None;
    }
    let callee = SourceSpan::new(tokens.span(first)?.start, tokens.span(open - 1)?.end);
    let mut edits = vec![SuggestedEdit { span: callee, replacement: rewrite.callee.to_owned() }];
    if let Some(label) = rewrite.label {
        edits.push(label_edit(tokens, open, label)?);
    }
    let applicability =
        if rewrite.safe { SuggestionApplicability::Safe } else { SuggestionApplicability::Review };
    Some(SuggestedFix {
        title: format!("write the call with `{}`", rewrite.callee),
        applicability,
        edits,
    })
}

/// The edit that gives the first argument of the call opened at `open` the
/// label `label`: it replaces the label that is written, or inserts one.
fn label_edit(tokens: &FileTokens, open: usize, label: &str) -> Option<SuggestedEdit> {
    let first = open + 1;
    let named = tokens.identifier(first).is_some()
        && tokens.kind(first + 1) == Some(&crate::lexer::TokenKind::Colon);
    let span = tokens.span(first)?;
    Some(if named {
        SuggestedEdit { span, replacement: label.to_owned() }
    } else {
        SuggestedEdit {
            span: SourceSpan::new(span.start, span.start),
            replacement: format!("{label}: "),
        }
    })
}
