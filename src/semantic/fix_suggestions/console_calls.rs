use crate::lexer::SourceSpan;
use crate::semantic::ConsoleFormRewrite;

use super::source_tokens::FileTokens;
use super::suggestion::{SuggestedEdit, SuggestedFix, SuggestionApplicability};

/// The fix of an unlabelled console call (`E1021`, REQ-STD-0017): the call is
/// written with the console call and the label of the labelled form.
///
/// The error spans the whole call. The fix replaces the callee, with its path
/// when it has one, by the name of the intrinsic. When the new form has another
/// label than the one written, it replaces that label, or writes it in front of
/// an argument that was written without one, and writes `abs` in front of a
/// `String` or `Buffer` binding given without a role. It is `Safe` when the
/// analyzer found a label for the type of the value; otherwise it is `Review`.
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
        let mut label = label_edit(tokens, open, label)?;
        let role = matches!(rewrite.label, Some("string" | "buffer"))
            .then(|| observed_role_edit(tokens, open))
            .flatten();
        match role {
            // An inserted label and the role go in front of the same token: one edit.
            Some(role) if role.span == label.span => label.replacement.push_str(&role.replacement),
            Some(role) => edits.push(role),
            None => {}
        }
        edits.push(label);
    }
    let applicability =
        if rewrite.safe { SuggestionApplicability::Safe } else { SuggestionApplicability::Review };
    Some(SuggestedFix {
        title: format!("write the call with `{}`", rewrite.callee),
        applicability,
        edits,
    })
}

/// The edit that writes `abs` in front of a `String` or `Buffer` binding that the call gives
/// without a role (REQ-OWN-0090): the console call observes that participant. A literal, a
/// call result or a value that already has its role gets no edit.
fn observed_role_edit(tokens: &FileTokens, open: usize) -> Option<SuggestedEdit> {
    let first = open + 1;
    let named = tokens.identifier(first).is_some()
        && tokens.kind(first + 1) == Some(&crate::lexer::TokenKind::Colon);
    let value = if named { first + 2 } else { first };
    tokens.identifier(value)?;
    if tokens.kind(value + 1) == Some(&crate::lexer::TokenKind::LeftParen) {
        return None;
    }
    let at = tokens.span(value)?.start;
    Some(SuggestedEdit { span: SourceSpan::new(at, at), replacement: "abs ".to_owned() })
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
