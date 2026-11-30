use crate::ast::{Program, Role};
use crate::lexer::{SourceSpan, TokenKind};

use super::declarations::{binding_role, find_verb};
use super::source_tokens::FileTokens;
use super::suggestion::{SuggestedEdit, SuggestedFix, SuggestionApplicability};

/// The fix that writes the role the parameter declares at the call, in place
/// of the role the call wrote or, for an `ins` parameter, where the call wrote
/// none.
///
/// The error points at the argument's value. The role keyword is the token
/// before it (after the `name:` of a named argument). A fix is offered only
/// for a plain binding that can play the declared role, judged from how the
/// binding was declared; whether it is still active is left to the next check.
/// A view is never offered as an owner. Changing who owns a value changes the
/// program, so the fix is `Review`.
pub(super) fn use_declared_role(
    error_span: SourceSpan,
    callee: &str,
    parameter: &str,
    programs: &[&Program],
    tokens: &FileTokens,
) -> Option<SuggestedFix> {
    let declared = find_verb(programs, callee)?
        .params
        .iter()
        .find(|candidate| candidate.name == parameter)?
        .role
        .clone();
    let value = tokens.starting_at(error_span.start)?;
    let argument = tokens.identifier(value)?;
    if !matches!(tokens.kind(value + 1)?, TokenKind::Comma | TokenKind::RightParen) {
        return None;
    }
    let held = binding_role(programs, error_span, argument)?;
    if !can_play(&held, &declared) {
        return None;
    }
    let keyword = keyword(&declared);
    let before = value.checked_sub(1)?;
    let edit = match written_role(tokens, before) {
        Some(written) if written == declared => return None,
        Some(_) => SuggestedEdit { span: tokens.span(before)?, replacement: keyword.to_owned() },
        None if declared == Role::Ins => {
            let at = tokens.span(value)?.start;
            SuggestedEdit { span: SourceSpan::new(at, at), replacement: format!("{keyword} ") }
        }
        None => return None,
    };
    Some(SuggestedFix {
        title: format!("use `{keyword}`"),
        applicability: SuggestionApplicability::Review,
        edits: vec![edit],
    })
}

/// The fix that declares a local binding `erg` in place of `ins`
/// (REQ-VIEW-0090).
///
/// The error points at the declaration, which starts with the role keyword.
/// An `ins` binding was a mutable local that the compiler already treated as
/// its owner; `erg` is that owner, so nothing but the keyword changes and the
/// fix is `Safe`.
pub(super) fn declare_as_owner(
    error_span: SourceSpan,
    tokens: &FileTokens,
) -> Option<SuggestedFix> {
    let keyword = tokens.starting_at(error_span.start)?;
    if tokens.kind(keyword)? != &TokenKind::Ins {
        return None;
    }
    Some(SuggestedFix {
        title: "declare it with `erg`".to_owned(),
        applicability: SuggestionApplicability::Safe,
        edits: vec![SuggestedEdit { span: tokens.span(keyword)?, replacement: "erg".to_owned() }],
    })
}

/// The role keyword at token `index`, when it is one.
fn written_role(tokens: &FileTokens, index: usize) -> Option<Role> {
    match tokens.kind(index)? {
        TokenKind::Erg => Some(Role::Erg),
        TokenKind::Abs => Some(Role::Abs),
        TokenKind::Dat => Some(Role::Dat),
        TokenKind::Ins => Some(Role::Ins),
        _ => None,
    }
}

/// Whether a binding declared with role `held` can be passed where `declared`
/// is required: any binding can be viewed, and only an owner or an exclusive
/// loan can be given or loaned on.
fn can_play(held: &Role, declared: &Role) -> bool {
    *declared == Role::Abs || *held != Role::Abs
}

fn keyword(role: &Role) -> &'static str {
    match role {
        Role::Erg => "erg",
        Role::Abs => "abs",
        Role::Dat => "dat",
        Role::Ins => "ins",
    }
}
