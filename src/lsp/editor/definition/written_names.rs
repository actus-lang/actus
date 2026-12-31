//! Where a text writes a name: in the span of a declaration, and in the span of a use, which can
//! hold more than the name.

use crate::lexer::{SourceSpan, Token, TokenKind, scan};

pub(in crate::lsp::editor) fn identifier_span(
    source: &str,
    span: SourceSpan,
    name: &str,
) -> Option<SourceSpan> {
    let (tokens, _) = scan(source.get(span.start..span.end)?);
    tokens.into_iter().find_map(|token| match token.kind {
        TokenKind::Identifier(identifier) if identifier == name => {
            Some(SourceSpan::new(span.start + token.span.start, span.start + token.span.end))
        }
        _ => None,
    })
}

/// The place in `span` of `source` that writes the declaration `name`, with the module in front of
/// it: the span of a use can hold more than the name, such as the types that it is applied to. A
/// span that is one name alone names the declaration too, as `Self` does.
///
/// REQ-DIAG-0018
pub(in crate::lsp::editor) fn written_name(
    source: &str,
    span: SourceSpan,
    name: &str,
) -> Option<SourceSpan> {
    let text = source.get(span.start..span.end)?;
    let tokens = scan(text).0;
    let identifiers = |token: &Token| matches!(token.kind, TokenKind::Identifier(_));
    let mut paths = Vec::new();
    let mut index = 0;
    while let Some(first) = tokens.get(index) {
        if !identifiers(first) {
            index += 1;
            continue;
        }
        while matches!(tokens.get(index + 1).map(|token| &token.kind), Some(TokenKind::ColonColon))
            && tokens.get(index + 2).is_some_and(identifiers)
        {
            index += 2;
        }
        paths.push((first.span.start, tokens[index].span));
        index += 1;
    }
    let named = paths.iter().find(|(_, last)| &text[last.start..last.end] == name);
    let alone = || paths.first().filter(|(start, last)| *start == 0 && last.end == text.len());
    let (start, last) = named.or_else(alone)?;
    Some(SourceSpan::new(span.start + start, span.start + last.end))
}

/// The variant that `rest` of `source` writes after the name of its enum and the types that the
/// enum is applied to.
///
/// REQ-DIAG-0018
pub(in crate::lsp::editor) fn written_variant(
    source: &str,
    rest: SourceSpan,
) -> Option<SourceSpan> {
    let tokens = scan(source.get(rest.start..rest.end)?).0;
    let mut open = 0usize;
    let after = tokens.iter().position(|token| {
        match token.kind {
            TokenKind::LeftBracket => open += 1,
            TokenKind::RightBracket => open = open.saturating_sub(1),
            _ => return open == 0,
        }
        false
    })?;
    let [dot, variant] = tokens.get(after..after + 2)? else { return None };
    let written = matches!((&dot.kind, &variant.kind), (TokenKind::Dot, TokenKind::Identifier(_)));
    let place = |offset: usize| rest.start + offset;
    written.then(|| SourceSpan::new(place(variant.span.start), place(variant.span.end)))
}
