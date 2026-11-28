use serde_json::{Value, json};

use crate::lexer::SourceSpan;

use super::super::{
    Diagnostic, DiagnosticFix, DiagnosticPhase, DiagnosticRelatedLocation, DiagnosticSeverity,
    FixApplicability, FixEdit, sort_diagnostics,
};
use super::render::line_column;

/// Where a diagnostic is, which decides what its JSON `span`, `start` and
/// `end` hold.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticPlace<'source> {
    /// In a file whose text is at hand: `span` holds byte offsets and `start`
    /// and `end` the 1-based line and the 1-based column counted in
    /// characters, the numbers the terminal prints after `at`.
    InSource(&'source str),
    /// Byte offsets only, because no text is at hand: `start` and `end` are
    /// `null`.
    ByteSpan,
    /// A finding about a whole file or the environment: `span`, `start` and
    /// `end` are `null`.
    WholeFile,
}

/// Serializes diagnostics into the stable machine-readable JSON contract.
///
/// The input is not mutated. A sorted copy is serialized so choosing JSON as
/// a renderer cannot change ordering observed by another renderer. No source
/// text is at hand, so `start` and `end` are `null`.
pub fn render_json_diagnostics(diagnostics: &[Diagnostic]) -> Result<String, serde_json::Error> {
    let mut sorted = diagnostics.to_vec();
    sort_diagnostics(&mut sorted);
    let values = sorted
        .iter()
        .map(|diagnostic| diagnostic_json(diagnostic, DiagnosticPlace::ByteSpan))
        .collect::<Vec<_>>();
    serde_json::to_string(&values)
}

/// The JSON object of one diagnostic, the one place that fixes its keys
/// (ADR-0127). All keys are snake_case.
///
/// A related location gets its `start` and `end` when the text of its file is
/// at hand: it is the file of the diagnostic, unless the location names
/// another path. A fix edit follows the same rule, and an edit without a path
/// names the diagnostic's own file.
pub fn diagnostic_json(diagnostic: &Diagnostic, place: DiagnosticPlace<'_>) -> Value {
    let related = diagnostic
        .related_locations()
        .iter()
        .map(|location| related_json(diagnostic, location, place))
        .collect::<Vec<_>>();
    let mut entry = json!({
        "code": diagnostic.code(),
        "severity": severity_name(diagnostic.severity()),
        "phase": phase_name(diagnostic.phase()),
        "message": diagnostic.message(),
        "explanation": diagnostic.explanation(),
        "source_path": diagnostic.source_path(),
        "suggestion": diagnostic.suggestion(),
        "related": related,
        "fixes": diagnostic
            .fixes()
            .iter()
            .map(|fix| fix_json(diagnostic, fix, place))
            .collect::<Vec<_>>(),
    });
    add_place(&mut entry, diagnostic.span(), place);
    entry
}

fn related_json(
    diagnostic: &Diagnostic,
    location: &DiagnosticRelatedLocation,
    place: DiagnosticPlace<'_>,
) -> Value {
    let same_file =
        location.source_path().is_none_or(|path| Some(path) == diagnostic.source_path());
    let place = match place {
        DiagnosticPlace::InSource(_) if same_file => place,
        _ => DiagnosticPlace::ByteSpan,
    };
    let mut entry = json!({
        "message": location.message(),
        "source_path": location.source_path(),
    });
    add_place(&mut entry, location.span(), place);
    entry
}

fn fix_json(diagnostic: &Diagnostic, fix: &DiagnosticFix, place: DiagnosticPlace<'_>) -> Value {
    let edits =
        fix.edits().iter().map(|edit| edit_json(diagnostic, edit, place)).collect::<Vec<_>>();
    json!({
        "title": fix.title(),
        "applicability": match fix.applicability() {
            FixApplicability::Safe => "safe",
            FixApplicability::Review => "review",
        },
        "edits": edits,
    })
}

fn edit_json(diagnostic: &Diagnostic, edit: &FixEdit, place: DiagnosticPlace<'_>) -> Value {
    let source_path = edit.source_path().or(diagnostic.source_path());
    let place = match place {
        DiagnosticPlace::InSource(_) if source_path == diagnostic.source_path() => place,
        _ => DiagnosticPlace::ByteSpan,
    };
    let mut entry = json!({
        "source_path": source_path,
        "replacement": edit.replacement(),
    });
    add_place(&mut entry, edit.span(), place);
    entry
}

/// Adds the `span`, `start` and `end` entries of a location to `entry`.
fn add_place(entry: &mut Value, span: SourceSpan, place: DiagnosticPlace<'_>) {
    let (span, start, end) = match place {
        DiagnosticPlace::WholeFile => (Value::Null, Value::Null, Value::Null),
        DiagnosticPlace::ByteSpan => (json_span(span), Value::Null, Value::Null),
        DiagnosticPlace::InSource(source) => {
            (json_span(span), json_position(source, span.start), json_position(source, span.end))
        }
    };
    entry["span"] = span;
    entry["start"] = start;
    entry["end"] = end;
}

fn json_position(source: &str, byte_offset: usize) -> Value {
    let (line, column) = line_column(source, byte_offset);
    json!({ "line": line, "column": column })
}

fn json_span(span: SourceSpan) -> Value {
    json!({ "start": span.start, "end": span.end })
}

fn phase_name(phase: DiagnosticPhase) -> &'static str {
    match phase {
        DiagnosticPhase::Configuration => "configuration",
        DiagnosticPhase::Conformance => "conformance",
        DiagnosticPhase::Lexical => "lexical",
        DiagnosticPhase::Parser => "parser",
        DiagnosticPhase::Module => "module",
        DiagnosticPhase::Target => "target",
        DiagnosticPhase::Semantic => "semantic",
        DiagnosticPhase::Codegen => "codegen",
        DiagnosticPhase::Unclassified => "unclassified",
    }
}

fn severity_name(severity: DiagnosticSeverity) -> &'static str {
    match severity {
        DiagnosticSeverity::Error => "error",
        DiagnosticSeverity::Warning => "warning",
    }
}
