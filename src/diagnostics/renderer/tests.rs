use serde_json::Value;

use crate::lexer::SourceSpan;

use super::super::{
    Diagnostic, DiagnosticCode, DiagnosticFix, DiagnosticRelatedLocation, FixApplicability, FixEdit,
};
use super::{DiagnosticPlace, diagnostic_json, render_json_diagnostics};

/// A line that starts with two characters of two bytes each, so a byte
/// offset and a column differ.
const SOURCE: &str = "first\n\u{e9}\u{e9}x = 1;\n";

fn diagnostic_at(span: SourceSpan) -> Diagnostic {
    Diagnostic::error(DiagnosticCode::UNDECLARED_IDENTIFIER.as_str(), span, "unknown name")
        .with_source_path("src/main.act")
}

#[test]
fn keys_are_snake_case() {
    let related = DiagnosticRelatedLocation::new(None, SourceSpan::new(0, 1), "first use");
    let entry = diagnostic_json(
        &diagnostic_at(SourceSpan::new(0, 1)).with_related_location(related),
        DiagnosticPlace::ByteSpan,
    );
    let mut keys: Vec<_> = entry.as_object().expect("object").keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "code",
            "end",
            "explanation",
            "fixes",
            "message",
            "phase",
            "related",
            "severity",
            "source_path",
            "span",
            "start",
            "suggestion"
        ]
    );
    let mut related_keys: Vec<_> =
        entry["related"][0].as_object().expect("object").keys().cloned().collect();
    related_keys.sort();
    assert_eq!(related_keys, ["end", "message", "source_path", "span", "start"]);
}

#[test]
fn a_column_counts_characters_not_bytes() {
    // `x` is at byte 10 (6 for `first\n`, then 2 + 2 bytes) and is the third
    // character of its line.
    let offset = SOURCE.find('x').expect("x");
    assert_eq!(offset, 10);
    let span = SourceSpan::new(offset, offset + 1);
    let entry = diagnostic_json(&diagnostic_at(span), DiagnosticPlace::InSource(SOURCE));
    assert_eq!(entry["span"]["start"], 10);
    assert_eq!(entry["start"], serde_json::json!({ "line": 2, "column": 3 }));
    assert_eq!(entry["end"], serde_json::json!({ "line": 2, "column": 4 }));
}

#[test]
fn a_related_location_in_the_same_file_gets_a_position() {
    let related = DiagnosticRelatedLocation::new(None, SourceSpan::new(0, 5), "declared here");
    let diagnostic = diagnostic_at(SourceSpan::new(10, 11)).with_related_location(related);
    let entry = diagnostic_json(&diagnostic, DiagnosticPlace::InSource(SOURCE));
    assert_eq!(entry["related"][0]["start"], serde_json::json!({ "line": 1, "column": 1 }));
    assert_eq!(entry["related"][0]["end"], serde_json::json!({ "line": 1, "column": 6 }));
}

#[test]
fn a_related_location_in_another_file_has_no_position() {
    let related = DiagnosticRelatedLocation::new(
        Some("src/other.act".to_owned()),
        SourceSpan::new(0, 5),
        "declared elsewhere",
    );
    let diagnostic = diagnostic_at(SourceSpan::new(10, 11)).with_related_location(related);
    let entry = diagnostic_json(&diagnostic, DiagnosticPlace::InSource(SOURCE));
    assert_eq!(entry["related"][0]["span"]["end"], 5);
    assert_eq!(entry["related"][0]["start"], Value::Null);
}

#[test]
fn a_whole_file_diagnostic_has_no_span_or_position() {
    let entry = diagnostic_json(&diagnostic_at(SourceSpan::new(0, 0)), DiagnosticPlace::WholeFile);
    for key in ["span", "start", "end"] {
        assert_eq!(entry[key], Value::Null, "{key}");
    }
    assert_eq!(entry["source_path"], "src/main.act");
}

#[test]
fn the_list_renderer_has_byte_spans_and_no_positions() {
    let encoded = render_json_diagnostics(&[diagnostic_at(SourceSpan::new(10, 11))])
        .expect("diagnostics should serialize");
    let entries: Value = serde_json::from_str(&encoded).expect("valid JSON");
    assert_eq!(entries[0]["span"]["start"], 10);
    assert_eq!(entries[0]["start"], Value::Null);
    assert_eq!(entries[0]["end"], Value::Null);
}

fn fix_with(edits: Vec<FixEdit>, applicability: FixApplicability) -> DiagnosticFix {
    DiagnosticFix::new("rename to `xy`", applicability, edits).expect("applicable edits")
}

#[test]
fn a_diagnostic_without_a_fix_has_an_empty_fixes_list() {
    let entry = diagnostic_json(&diagnostic_at(SourceSpan::new(0, 1)), DiagnosticPlace::ByteSpan);
    assert_eq!(entry["fixes"], serde_json::json!([]));
}

#[test]
fn a_fix_has_a_title_an_applicability_and_located_edits() {
    // `x` is the third character of line 2 and at byte 10.
    let edit = FixEdit::new(None, SourceSpan::new(10, 11), "xy");
    let fix = fix_with(vec![edit], FixApplicability::Safe);
    let diagnostic = diagnostic_at(SourceSpan::new(10, 11)).with_fix(fix);
    let entry = diagnostic_json(&diagnostic, DiagnosticPlace::InSource(SOURCE));
    assert_eq!(
        entry["fixes"],
        serde_json::json!([{
            "title": "rename to `xy`",
            "applicability": "safe",
            "edits": [{
                "source_path": "src/main.act",
                "span": { "start": 10, "end": 11 },
                "start": { "line": 2, "column": 3 },
                "end": { "line": 2, "column": 4 },
                "replacement": "xy"
            }]
        }])
    );
}

#[test]
fn a_review_fix_says_review() {
    let fix =
        fix_with(vec![FixEdit::new(None, SourceSpan::new(0, 1), "")], FixApplicability::Review);
    let entry = diagnostic_json(
        &diagnostic_at(SourceSpan::new(0, 1)).with_fix(fix),
        DiagnosticPlace::ByteSpan,
    );
    assert_eq!(entry["fixes"][0]["applicability"], "review");
    assert_eq!(entry["fixes"][0]["edits"][0]["start"], Value::Null);
}

#[test]
fn an_edit_in_another_file_names_it_and_has_no_position() {
    let edits = vec![
        FixEdit::new(None, SourceSpan::new(10, 11), "a"),
        FixEdit::new(Some("src/other.act".to_owned()), SourceSpan::new(0, 5), "b"),
    ];
    let diagnostic =
        diagnostic_at(SourceSpan::new(10, 11)).with_fix(fix_with(edits, FixApplicability::Safe));
    let entry = diagnostic_json(&diagnostic, DiagnosticPlace::InSource(SOURCE));
    let edits = &entry["fixes"][0]["edits"];
    assert_eq!(edits[0]["source_path"], "src/main.act");
    assert_eq!(edits[0]["start"], serde_json::json!({ "line": 2, "column": 3 }));
    assert_eq!(edits[1]["source_path"], "src/other.act");
    assert_eq!(edits[1]["start"], Value::Null);
    assert_eq!(edits[1]["span"]["end"], 5);
}
