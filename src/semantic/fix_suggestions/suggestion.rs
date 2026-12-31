use crate::ast::Program;
use crate::lexer::SourceSpan;
use crate::semantic::{SemanticError, SemanticErrorKind};

use super::source_tokens::FileTokens;
use super::{argument_role, arm_removal, console_calls, dotted_calls, renames, unhandled_results};

/// Whether a suggested fix may be applied without a look.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SuggestionApplicability {
    /// Applying it cannot change what the program means.
    Safe,
    /// It changes behavior or removes code, so someone must look first.
    Review,
}

/// One text replacement of a suggested fix. An empty span inserts and an empty
/// replacement deletes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SuggestedEdit {
    /// The replaced bytes, in the offsets of the error that was given.
    pub(crate) span: SourceSpan,
    pub(crate) replacement: String,
}

/// One way to correct the program, as plain data. The diagnostics layer turns
/// it into a checked `DiagnosticFix`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SuggestedFix {
    pub(crate) title: String,
    pub(crate) applicability: SuggestionApplicability,
    pub(crate) edits: Vec<SuggestedEdit>,
}

/// The fixes for a semantic error, possibly none.
///
/// `programs` are the programs the error was found in: the declarations that
/// the error names (a struct, an enum, a verb) are looked up in them, and the
/// program that holds the error's place is used to find the binding an
/// argument names. `source` is the text of the error's file and `base` the
/// number that turns an offset in `source` into an offset of `error` (0 when
/// the error was made from `source` alone, the file's base in the source map
/// otherwise). The edits use the offsets of `error`.
///
/// A fix is returned only where the correct edit is unambiguous. The function
/// reads nothing but its arguments and keeps nothing between calls.
pub(crate) fn suggest_semantic_fixes(
    error: &SemanticError,
    programs: &[&Program],
    source: &str,
    base: usize,
) -> Vec<SuggestedFix> {
    let Some(tokens) = FileTokens::scan(source, base) else { return Vec::new() };
    if let SemanticErrorKind::UnhandledValueIgnored(value) = &error.kind {
        return unhandled_results::handle_or_discard(error.span, value, &tokens);
    }
    let fix = match &error.kind {
        SemanticErrorKind::UnreachablePattern { .. } => {
            arm_removal::remove_arm(error.span, source, &tokens, "remove the unreachable arm")
        }
        SemanticErrorKind::DuplicatePattern { .. } => {
            arm_removal::remove_arm(error.span, source, &tokens, "remove the repeated arm")
        }
        SemanticErrorKind::InvalidArgumentRole { declared: Some(declared), .. } => {
            argument_role::use_declared_role(error.span, declared, programs, &tokens)
        }
        SemanticErrorKind::InvalidArgumentRole { callee, parameter, declared: None } => {
            argument_role::use_intrinsic_role(error.span, callee, parameter, &tokens)
        }
        SemanticErrorKind::InvalidBindingRole { name, .. } => {
            argument_role::declare_as_owner(error.span, name, programs, &tokens)
        }
        SemanticErrorKind::DottedCallForm { method, rewrite: Some(rewrite) } => {
            dotted_calls::use_one_form(error.span, method, rewrite, &tokens)
        }
        SemanticErrorKind::UnlabelledConsoleValue { rewrite, .. } => {
            console_calls::use_console_form(error.span, rewrite, &tokens)
        }
        SemanticErrorKind::UnknownParameter { name, parameters, .. } => {
            renames::rename_parameter(error.span, name, parameters, &tokens)
        }
        SemanticErrorKind::UnknownStructField { struct_name, field } => {
            renames::rename_field(error.span, struct_name, field, programs, &tokens)
        }
        SemanticErrorKind::UnknownEnumVariant { enum_name, variant } => {
            renames::rename_variant(error.span, enum_name, variant, programs, &tokens)
        }
        _ => None,
    };
    fix.into_iter().collect()
}
