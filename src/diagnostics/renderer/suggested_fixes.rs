use crate::ast::Program;
use crate::lexer::SourceSpan;
use crate::parser::{ParseError, missing_token_fix};
use crate::semantic::{
    SemanticError, SuggestedFix, SuggestionApplicability, suggest_semantic_fixes,
};

use super::super::{DiagnosticFix, FixApplicability, FixEdit};

/// The fixes for a parse error, as checked diagnostic fixes.
///
/// `source` is the text of the error's file and `base` the number that turns
/// an offset in it into an offset of `error` (see
/// `crate::parser::missing_token_fix`). The edits use the offsets of `error`,
/// so they are localized together with the diagnostic. The function keeps no
/// state: the same arguments always give the same fixes.
pub(crate) fn parse_error_fixes(
    error: &ParseError,
    source: &str,
    base: usize,
) -> Vec<DiagnosticFix> {
    let Some(missing) = missing_token_fix(error, source, base) else { return Vec::new() };
    let at = SourceSpan::new(missing.insertion_point, missing.insertion_point);
    let title = format!("insert `{}`", missing.token);
    let edit = FixEdit::new(None, at, missing.token);
    DiagnosticFix::new(title, FixApplicability::Safe, vec![edit]).into_iter().collect()
}

/// The fixes for a semantic error, as checked diagnostic fixes.
///
/// `programs` are the programs the error was found in, `source` the text of
/// the error's file and `base` the number that turns an offset in it into an
/// offset of `error` (see `crate::semantic::suggest_semantic_fixes`). A
/// suggestion whose edits break the application rules is dropped. The function
/// keeps no state, so a language server can call it for any error it holds.
pub(crate) fn semantic_error_fixes(
    error: &SemanticError,
    programs: &[&Program],
    source: &str,
    base: usize,
) -> Vec<DiagnosticFix> {
    suggest_semantic_fixes(error, programs, source, base)
        .into_iter()
        .filter_map(diagnostic_fix)
        .collect()
}

fn diagnostic_fix(suggestion: SuggestedFix) -> Option<DiagnosticFix> {
    let applicability = match suggestion.applicability {
        SuggestionApplicability::Safe => FixApplicability::Safe,
        SuggestionApplicability::Review => FixApplicability::Review,
    };
    let edits = suggestion
        .edits
        .into_iter()
        .map(|edit| FixEdit::new(None, edit.span, edit.replacement))
        .collect();
    DiagnosticFix::new(suggestion.title, applicability, edits).ok()
}
