use crate::ast::Program;
use crate::lexer::{SourceSpan, TokenKind};
use crate::semantic::name_suggestion::closest_name;

use super::declarations::{find_enum, find_struct, find_verb};
use super::source_tokens::FileTokens;
use super::suggestion::{SuggestedEdit, SuggestedFix, SuggestionApplicability};

/// The `Safe` fix that renames the identifier at `name_span` to `name`.
fn rename(name_span: SourceSpan, name: String) -> SuggestedFix {
    SuggestedFix {
        title: format!("rename to `{name}`"),
        applicability: SuggestionApplicability::Safe,
        edits: vec![SuggestedEdit { span: name_span, replacement: name }],
    }
}

/// Renames the unknown parameter name of a call argument to the one declared
/// parameter it is closest to. Parameters that another argument of the call
/// already names are not offered, because this argument cannot mean them.
///
/// The error points at the argument's value, so the name is found as the
/// identifier and `:` before it (and before a role keyword, when there is one).
pub(super) fn rename_parameter(
    error_span: SourceSpan,
    callee: &str,
    wrong: &str,
    programs: &[&Program],
    tokens: &FileTokens,
) -> Option<SuggestedFix> {
    let value = tokens.starting_at(error_span.start)?;
    let mut colon = value.checked_sub(1)?;
    if matches!(
        tokens.kind(colon)?,
        TokenKind::Erg | TokenKind::Abs | TokenKind::Dat | TokenKind::Ins
    ) {
        colon = colon.checked_sub(1)?;
    }
    let name = colon.checked_sub(1)?;
    if tokens.kind(colon)? != &TokenKind::Colon || tokens.identifier(name)? != wrong {
        return None;
    }
    let named = tokens.named_entries(tokens.enclosing_open(name)?);
    let verb = find_verb(programs, callee)?;
    let candidates = verb
        .params
        .iter()
        .map(|parameter| parameter.name.as_str())
        .filter(|candidate| !named.contains(candidate));
    Some(rename(tokens.span(name)?, closest_name(wrong, candidates)?))
}

/// Renames an unknown field, written either as the name of a struct literal's
/// initializer (`Point { zed: 1 }`) or after a dot (`point.zed`), to the one
/// declared field it is closest to. A field the literal already initializes is
/// not offered.
pub(super) fn rename_field(
    error_span: SourceSpan,
    struct_name: &str,
    wrong: &str,
    programs: &[&Program],
    tokens: &FileTokens,
) -> Option<SuggestedFix> {
    let definition = find_struct(programs, struct_name)?;
    let declared = definition.fields.iter().map(|field| field.name.as_str());
    if let Some(name) = tokens.starting_at(error_span.start)
        && tokens.identifier(name) == Some(wrong)
        && tokens.kind(name + 1) == Some(&TokenKind::Colon)
    {
        let initialized = tokens.named_entries(tokens.enclosing_open(name)?);
        let candidates = declared.filter(|candidate| !initialized.contains(candidate));
        return Some(rename(tokens.span(name)?, closest_name(wrong, candidates)?));
    }
    let name = tokens.ending_at(error_span.end)?;
    if tokens.identifier(name)? != wrong || tokens.kind(name.checked_sub(1)?)? != &TokenKind::Dot {
        return None;
    }
    Some(rename(tokens.span(name)?, closest_name(wrong, declared)?))
}

/// Renames an unknown enum variant written after a dot (`Color.Gren`), in a
/// constructor or in a pattern that names no payload, to the one declared
/// variant it is closest to.
pub(super) fn rename_variant(
    error_span: SourceSpan,
    enum_name: &str,
    wrong: &str,
    programs: &[&Program],
    tokens: &FileTokens,
) -> Option<SuggestedFix> {
    let definition = find_enum(programs, enum_name)?;
    let name = tokens.ending_at(error_span.end)?;
    if tokens.identifier(name)? != wrong || tokens.kind(name.checked_sub(1)?)? != &TokenKind::Dot {
        return None;
    }
    let declared = definition.variants.iter().map(|variant| variant.name.as_str());
    Some(rename(tokens.span(name)?, closest_name(wrong, declared)?))
}
