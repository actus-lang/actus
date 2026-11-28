//! Unit tests of the diagnostics module: building a fix.

use crate::lexer::SourceSpan;

use super::fix::*;

fn edit(path: Option<&str>, start: usize, end: usize, text: &str) -> FixEdit {
    FixEdit::new(path.map(str::to_owned), SourceSpan::new(start, end), text)
}

fn fix(edits: Vec<FixEdit>) -> Result<DiagnosticFix, FixError> {
    DiagnosticFix::new("title", FixApplicability::Safe, edits)
}

#[test]
fn sorts_edits_by_file_and_then_by_start() {
    let built = fix(vec![
        edit(Some("b.act"), 1, 2, ""),
        edit(None, 9, 10, ""),
        edit(Some("a.act"), 5, 6, ""),
        edit(None, 2, 3, ""),
    ])
    .unwrap();
    let order: Vec<_> = built.edits().iter().map(|e| (e.source_path(), e.span().start)).collect();
    assert_eq!(order, [(None, 2), (None, 9), (Some("a.act"), 5), (Some("b.act"), 1)]);
}

#[test]
fn rejects_overlapping_edits_of_one_file() {
    let overlap = fix(vec![edit(None, 1, 5, ""), edit(None, 4, 6, "x")]);
    assert_eq!(overlap, Err(FixError::OverlappingEdits));
    let inside = fix(vec![edit(None, 1, 5, ""), edit(None, 3, 3, "x")]);
    assert_eq!(inside, Err(FixError::OverlappingEdits));
}

#[test]
fn accepts_touching_edits_and_equal_spans_in_different_files() {
    assert!(fix(vec![edit(None, 1, 3, ""), edit(None, 3, 5, "x")]).is_ok());
    assert!(fix(vec![edit(None, 3, 3, "x"), edit(None, 3, 5, "")]).is_ok());
    assert!(fix(vec![edit(None, 1, 3, ""), edit(Some("a"), 1, 3, "")]).is_ok());
}

#[test]
fn rejects_two_insertions_at_one_position() {
    let shared = fix(vec![edit(None, 4, 4, "a"), edit(None, 4, 4, "b")]);
    assert_eq!(shared, Err(FixError::SharedInsertionPoint));
    assert!(fix(vec![edit(None, 4, 4, "a"), edit(Some("b"), 4, 4, "b")]).is_ok());
}

#[test]
fn rejects_an_empty_fix_and_an_inverted_span() {
    assert_eq!(fix(vec![]), Err(FixError::NoEdits));
    assert_eq!(fix(vec![edit(None, 5, 2, "")]), Err(FixError::InvertedSpan));
}

#[test]
fn keeps_the_applicability_it_was_built_with() {
    let edits = vec![edit(None, 0, 1, "")];
    let review = DiagnosticFix::new("t", FixApplicability::Review, edits).unwrap();
    assert_eq!(review.applicability(), FixApplicability::Review);
}
