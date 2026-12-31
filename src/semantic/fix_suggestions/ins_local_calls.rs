use crate::ast::{Program, Role};
use crate::lexer::TokenKind;

use super::declarations::{declares_method, find_verb};
use super::source_tokens::FileTokens;
use super::suggestion::SuggestedEdit;

/// The edits that write `ins ` before each argument of the scope of the `ins`
/// local `name`, declared at token `declaration`, that passes the binding with
/// no role to an `ins` parameter (REQ-CLI-0009).
///
/// Until REQ-VIEW-0090 an omitted role was inferred for such an argument,
/// because an `ins` local was a mutable binding the compiler already treated
/// as its owner. A local declared with `erg` is not inferred (REQ-OWN-0060),
/// so every call that relied on the inference needs the role written, or the
/// fixed program is rejected again. The scope runs from the declaration to the
/// end of the block that holds it. Only a plain name is an argument that was
/// inferred, and a call is recognised by a callee name that is the only verb
/// of that name with an `ins` parameter at the argument's place. No call of the
/// rejected program after its first error was resolved, so a call that names a
/// receiver is left alone when a role has a method of the name
/// (REQ-CG-0095). The function reads only its arguments.
pub(super) fn role_insertions(
    declaration: usize,
    name: &str,
    programs: &[&Program],
    tokens: &FileTokens,
) -> Vec<SuggestedEdit> {
    let end = tokens
        .enclosing_open(declaration)
        .and_then(|open| tokens.closing_of(open))
        .unwrap_or_else(|| tokens.len());
    (declaration + 1..end)
        .filter(|index| tokens.identifier(*index) == Some(name))
        .filter(|index| passes_to_ins_parameter(*index, programs, tokens))
        .filter_map(|index| {
            let at = tokens.span(index)?.start;
            Some(SuggestedEdit {
                span: crate::lexer::SourceSpan::new(at, at),
                replacement: "ins ".to_owned(),
            })
        })
        .collect()
}

/// Whether the identifier at `value` is a whole argument of a call, written
/// with no role, whose parameter takes `ins`. A named argument is `name: value`;
/// a positional one is matched to its parameter by position.
fn passes_to_ins_parameter(value: usize, programs: &[&Program], tokens: &FileTokens) -> bool {
    let (start, parameter) = if tokens.kind(value.wrapping_sub(1)) == Some(&TokenKind::Colon) {
        let Some(name) = tokens.identifier(value.wrapping_sub(2)) else { return false };
        (value - 2, Some(name))
    } else {
        (value, None)
    };
    let delimited =
        matches!(tokens.kind(start.wrapping_sub(1)), Some(TokenKind::LeftParen | TokenKind::Comma))
            && matches!(tokens.kind(value + 1), Some(TokenKind::Comma | TokenKind::RightParen));
    let Some(open) = tokens.enclosing_open(start).filter(|_| delimited) else { return false };
    if tokens.kind(open) != Some(&TokenKind::LeftParen) {
        return false;
    }
    let Some(callee) = open.checked_sub(1).and_then(|before| tokens.identifier(before)) else {
        return false;
    };
    let names_receiver = tokens.identifier(open + 1) == Some("self")
        && tokens.kind(open + 2) == Some(&TokenKind::Colon);
    if names_receiver && declares_method(programs, callee) {
        return false;
    }
    let Some(verb) = find_verb(programs, callee) else { return false };
    let declared = match parameter {
        Some(name) => verb.params.iter().find(|candidate| candidate.name == name),
        None => verb.params.get(commas_before(open, start, tokens)),
    };
    declared.is_some_and(|candidate| candidate.role == Role::Ins)
}

/// The position of the argument that starts at `start` in the call opened at
/// `open`: the number of commas directly inside the call before it.
fn commas_before(open: usize, start: usize, tokens: &FileTokens) -> usize {
    let mut depth = 0usize;
    let mut commas = 0usize;
    for index in open + 1..start {
        match tokens.kind(index) {
            Some(TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace) => {
                depth += 1;
            }
            Some(TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace) => {
                depth = depth.saturating_sub(1);
            }
            Some(TokenKind::Comma) if depth == 0 => commas += 1,
            _ => {}
        }
    }
    commas
}
