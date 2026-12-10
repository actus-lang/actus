use crate::ast::{Program, Role};
use crate::lexer::{SourceSpan, TokenKind};

use super::declarations::{binding_role, find_verb};
use super::ins_local_calls;
use super::source_tokens::FileTokens;
use super::suggestion::{SuggestedEdit, SuggestedFix, SuggestionApplicability};

/// The fix that writes the role the parameter declares at the call, in place
/// of the role the call wrote or where the call wrote none.
///
/// The error points at the argument's value. The role keyword is the token
/// before it (after the `name:` of a named argument). A fix is offered only
/// for a plain binding, or a field path of one for an omitted `erg` or `dat`,
/// that can play the declared role, judged from how the binding was declared;
/// whether it is still active is left to the next check. A view is never
/// offered as an owner. Changing who owns a value changes the program, so the
/// fix is `Review`, except for an omitted `erg` or `dat`: the compiler already
/// executes that role, so writing it changes nothing but the source and the
/// fix is `Safe` (REQ-OWN-0078). An omitted `abs` is `Safe` for the same reason
/// (REQ-OWN-0089, REQ-DIAG-0028).
pub(super) fn use_declared_role(
    error_span: SourceSpan,
    callee: &str,
    parameter: &str,
    programs: &[&Program],
    tokens: &FileTokens,
) -> Option<SuggestedFix> {
    let Some(verb) = find_verb(programs, callee) else {
        return use_intrinsic_role(error_span, callee, parameter, tokens);
    };
    let declared = verb.params.iter().find(|candidate| candidate.name == parameter)?.role.clone();
    let value = tokens.starting_at(error_span.start)?;
    let (root, last) = argument_path(tokens, value)?;
    if !matches!(tokens.kind(last + 1)?, TokenKind::Comma | TokenKind::RightParen) {
        return None;
    }
    let held = binding_role(programs, error_span, root)?;
    if !can_play(&held, &declared) {
        return None;
    }
    let keyword = keyword(&declared);
    let before = value.checked_sub(1)?;
    let plain = last == value;
    let (edit, applicability) = match written_role(tokens, before) {
        Some(written) if written == declared => return None,
        Some(_) if plain => (
            SuggestedEdit { span: tokens.span(before)?, replacement: keyword.to_owned() },
            SuggestionApplicability::Review,
        ),
        None if matches!(declared, Role::Dat | Role::Erg) => {
            (insertion(tokens, value, keyword)?, SuggestionApplicability::Safe)
        }
        // A participant given to an `abs` parameter writes its role; the call observed it
        // before the rule, so writing `abs` changes only the source.
        None if declared == Role::Abs => {
            (insertion(tokens, value, keyword)?, SuggestionApplicability::Safe)
        }
        None if plain && declared == Role::Ins => {
            (insertion(tokens, value, keyword)?, SuggestionApplicability::Review)
        }
        _ => return None,
    };
    Some(SuggestedFix { title: format!("use `{keyword}`"), applicability, edits: vec![edit] })
}

/// The fix that writes the role an intrinsic declares for a participant the
/// call gave without one (ADR-0151): the intrinsic table's role, and `abs` for
/// the `String` or `Buffer` a console call writes. The intrinsic already
/// executed that role, so writing it changes nothing but the source and the
/// fix is `Safe` (REQ-OWN-0090, REQ-DIAG-0028).
fn use_intrinsic_role(
    error_span: SourceSpan,
    callee: &str,
    parameter: &str,
    tokens: &FileTokens,
) -> Option<SuggestedFix> {
    use crate::ast::IntrinsicKind;
    let kind = crate::ast::lookup_call_intrinsic(callee)?;
    let declared = if matches!(
        kind,
        IntrinsicKind::Print
            | IntrinsicKind::Eprint
            | IntrinsicKind::Println
            | IntrinsicKind::Eprintln
    ) {
        Role::Abs
    } else {
        let spec = kind.spec();
        let index = spec.parameters.iter().position(|name| *name == parameter)?;
        spec.roles.get(index)?.clone()?
    };
    let value = tokens.starting_at(error_span.start)?;
    let (_, last) = argument_path(tokens, value)?;
    if !matches!(tokens.kind(last + 1)?, TokenKind::Comma | TokenKind::RightParen) {
        return None;
    }
    if written_role(tokens, value.checked_sub(1)?).is_some() {
        return None;
    }
    let keyword = keyword(&declared);
    Some(SuggestedFix {
        title: format!("use `{keyword}`"),
        applicability: SuggestionApplicability::Safe,
        edits: vec![insertion(tokens, value, keyword)?],
    })
}

/// The edit that writes `keyword` and a space in front of token `value`.
fn insertion(tokens: &FileTokens, value: usize, keyword: &str) -> Option<SuggestedEdit> {
    let at = tokens.span(value)?.start;
    Some(SuggestedEdit { span: SourceSpan::new(at, at), replacement: format!("{keyword} ") })
}

/// The root binding of the argument that starts at token `first` and the index
/// of its last token: a name, or a name followed by `.field` steps.
fn argument_path(tokens: &FileTokens, first: usize) -> Option<(&str, usize)> {
    let root = tokens.identifier(first)?;
    let mut last = first;
    while tokens.kind(last + 1) == Some(&TokenKind::Dot) {
        tokens.identifier(last + 2)?;
        last += 2;
    }
    Some((root, last))
}

/// The fix that declares a local binding `erg` in place of `ins`
/// (REQ-VIEW-0090), and writes `ins` at the calls that relied on the old
/// inference of an `ins` local (REQ-CLI-0009).
///
/// The error points at the declaration, which starts with the role keyword.
/// An `ins` binding was a mutable local that the compiler already treated as
/// its owner; `erg` is that owner, so only the keyword changes in the
/// declaration. A call in the binding's scope that passed the binding with no
/// role to an `ins` parameter was inferred; it now needs `ins` written, which
/// is the one meaning it had, so the fix stays `Safe` and the fixed program
/// checks in one round.
pub(super) fn declare_as_owner(
    error_span: SourceSpan,
    name: &str,
    programs: &[&Program],
    tokens: &FileTokens,
) -> Option<SuggestedFix> {
    let keyword = tokens.starting_at(error_span.start)?;
    if tokens.kind(keyword)? != &TokenKind::Ins {
        return None;
    }
    let mut edits =
        vec![SuggestedEdit { span: tokens.span(keyword)?, replacement: "erg".to_owned() }];
    edits.extend(ins_local_calls::role_insertions(keyword, name, programs, tokens));
    Some(SuggestedFix {
        title: "declare it with `erg`".to_owned(),
        applicability: SuggestionApplicability::Safe,
        edits,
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

pub(super) fn keyword(role: &Role) -> &'static str {
    match role {
        Role::Erg => "erg",
        Role::Abs => "abs",
        Role::Dat => "dat",
        Role::Ins => "ins",
    }
}
