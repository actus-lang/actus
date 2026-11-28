use std::path::Path;

use crate::SharedSourceMap;
use crate::ast::Program;
use crate::diagnostics::{
    Diagnostic, lex_diagnostic, parse_diagnostic, parse_error_fixes, semantic_diagnostic,
    semantic_error_fixes, sort_diagnostics,
};
use crate::lexer::SourceSpan;
use crate::parser::ParseError;
use crate::semantic::SemanticError;
use crate::session::FrontendError;

use super::reporting::{ColorPolicy, Finding, FindingSink, TerminalSink};

/// The findings of one source file, sorted: each diagnostic names `path` as its
/// own file and is located in `source`.
pub(super) fn file_findings(
    path: &Path,
    source: &str,
    mut diagnostics: Vec<Diagnostic>,
) -> Vec<Finding> {
    let source_path = path.display().to_string();
    for diagnostic in &mut diagnostics {
        *diagnostic = diagnostic.clone().with_source_path(source_path.clone());
    }
    sort_diagnostics(&mut diagnostics);
    diagnostics
        .into_iter()
        .map(|diagnostic| Finding::located(path, source, diagnostic, ColorPolicy::WhenTerminal))
        .collect()
}

pub(super) fn report_diagnostics(path: &Path, source: &str, diagnostics: Vec<Diagnostic>) {
    TerminalSink.report_all(file_findings(path, source, diagnostics));
}

/// The finding about a whole file, which has no line and column:
/// `<path>: error[E####]: message`. The path is the diagnostic's own.
pub(super) fn unlocated_finding(diagnostic: Diagnostic) -> Finding {
    let path = diagnostic.source_path().unwrap_or("<unknown>").to_owned();
    Finding::unlocated(Some(&path), diagnostic)
}

pub(super) fn report_unlocated_diagnostic(diagnostic: &Diagnostic) {
    TerminalSink.report(unlocated_finding(diagnostic.clone()));
}

/// The finding of a diagnostic whose span is in the source map, mapped to the
/// file it is in; a diagnostic the map does not know is in the fallback file,
/// whose text is `fallback_source`. Without that text the finding has no
/// place, because a span means nothing without the text it points into.
pub(super) fn mapped_finding(
    map: &SharedSourceMap,
    fallback_path: &Path,
    fallback_source: Option<&str>,
    diagnostic: Diagnostic,
) -> Finding {
    let mapped = map.lock().localize(&diagnostic);
    match (mapped, fallback_source) {
        (Some((path, source, diagnostic)), _) => {
            Finding::located(&path, source, diagnostic, ColorPolicy::WhenTerminal)
        }
        (None, Some(source)) => {
            Finding::located(fallback_path, source, diagnostic, ColorPolicy::WhenTerminal)
        }
        (None, None) => Finding::unlocated(Some(&fallback_path.display().to_string()), diagnostic),
    }
}

/// The findings of several diagnostics, mapped like [`mapped_finding`] and
/// sorted as diagnostics are.
pub(super) fn mapped_findings(
    map: &SharedSourceMap,
    fallback_path: &Path,
    fallback_source: &str,
    diagnostics: Vec<Diagnostic>,
) -> Vec<Finding> {
    let localized = diagnostics
        .into_iter()
        .map(|diagnostic| match map.lock().localize(&diagnostic) {
            Some((path, source, diagnostic)) => (path, source, diagnostic),
            None => (
                fallback_path.to_owned(),
                fallback_source.to_owned(),
                diagnostic.with_source_path(fallback_path.display().to_string()),
            ),
        })
        .collect::<Vec<_>>();
    let mut sorted = localized.iter().map(|entry| entry.2.clone()).collect::<Vec<_>>();
    sort_diagnostics(&mut sorted);
    let mut localized = localized;
    sorted
        .into_iter()
        .map(|diagnostic| {
            let index = localized
                .iter()
                .position(|entry| entry.2 == diagnostic)
                .expect("localized diagnostic must retain its source");
            let (path, source, diagnostic) = localized.remove(index);
            Finding::located(&path, source, diagnostic, ColorPolicy::WhenTerminal)
        })
        .collect()
}

/// The findings of a lexing or parsing failure of `path`.
pub(super) fn frontend_findings(
    source_map: &SharedSourceMap,
    path: &Path,
    source: &str,
    error: &FrontendError,
) -> Vec<Finding> {
    match error {
        FrontendError::Lex(errors) => {
            mapped_findings(source_map, path, source, errors.iter().map(lex_diagnostic).collect())
        }
        FrontendError::Parse(error) => {
            let diagnostic = parse_diagnostic_with_fixes(source_map, error);
            vec![mapped_finding(source_map, path, Some(source), diagnostic)]
        }
    }
}

pub(super) fn report_frontend_error(
    source_map: &SharedSourceMap,
    path: &Path,
    source: &str,
    error: &FrontendError,
) {
    TerminalSink.report_all(frontend_findings(source_map, path, source, error));
}

/// The text of the file that holds `span`, and the number that turns an offset
/// in it into an offset of the source map (the base of the file).
fn file_text_at(map: &SharedSourceMap, span: SourceSpan) -> Option<(String, usize)> {
    let location = map.lock().location(span)?;
    Some((location.source, span.start - location.span.start))
}

/// The diagnostic of a parse error with the fixes the check offers for it.
/// The edits are in source-map offsets, like the span, until the diagnostic
/// is localized.
pub(super) fn parse_diagnostic_with_fixes(map: &SharedSourceMap, error: &ParseError) -> Diagnostic {
    let diagnostic = parse_diagnostic(error);
    let Some((source, base)) = file_text_at(map, error.span) else { return diagnostic };
    parse_error_fixes(error, &source, base).into_iter().fold(diagnostic, Diagnostic::with_fix)
}

/// The diagnostic of a semantic error with the fixes the check offers for it.
/// `programs` are the programs the error was found in, which hold the
/// declarations the error names.
pub(super) fn semantic_diagnostic_with_fixes(
    map: &SharedSourceMap,
    error: &SemanticError,
    programs: &[&Program],
) -> Diagnostic {
    let diagnostic = semantic_diagnostic(error);
    let Some((source, base)) = file_text_at(map, error.span) else { return diagnostic };
    semantic_error_fixes(error, programs, &source, base)
        .into_iter()
        .fold(diagnostic, Diagnostic::with_fix)
}
