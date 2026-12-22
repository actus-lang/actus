use std::path::PathBuf;

use crate::diagnostics::{FixApplicability, line_column};
use crate::project::check::{CheckOutcome, Finding};

use super::outcome::{AppliedEdit, AppliedFix, ListedFix};

/// One fix of one diagnostic of a check, with where its diagnostic is.
#[derive(Clone, Debug)]
pub(super) struct Candidate {
    pub(super) code: String,
    pub(super) title: String,
    pub(super) applicability: FixApplicability,
    pub(super) path: PathBuf,
    pub(super) line: usize,
    pub(super) column: usize,
    /// Sorted by file, then span start.
    pub(super) edits: Vec<AppliedEdit>,
}

impl Candidate {
    pub(super) fn applied(&self) -> AppliedFix {
        AppliedFix {
            code: self.code.clone(),
            title: self.title.clone(),
            path: self.path.clone(),
            line: self.line,
            column: self.column,
            edits: self.edits.clone(),
        }
    }

    pub(super) fn listed(&self, reason: Option<&str>) -> ListedFix {
        ListedFix {
            code: self.code.clone(),
            title: self.title.clone(),
            path: self.path.clone(),
            line: self.line,
            column: self.column,
            reason: reason.map(str::to_owned),
            edits: self.edits.clone(),
        }
    }
}

/// Every fix of every located diagnostic of `outcome`, in the order of their
/// first edit: source path, span start, span end, then title (REQ-CLI-0002).
/// The order does not depend on the order the findings were reported in.
pub(super) fn candidates(outcome: &CheckOutcome) -> Vec<Candidate> {
    let mut found = Vec::new();
    for finding in &outcome.findings {
        let Finding::Located { path, source, diagnostic, .. } = finding else { continue };
        let (line, column) = line_column(source, diagnostic.span().start);
        for fix in diagnostic.fixes() {
            let mut edits: Vec<AppliedEdit> = fix
                .edits()
                .iter()
                .map(|edit| AppliedEdit {
                    path: edit.source_path().map_or_else(|| path.clone(), PathBuf::from),
                    span: edit.span(),
                    replacement: edit.replacement().to_owned(),
                })
                .collect();
            edits.sort_by(|left, right| {
                (&left.path, left.span.start, left.span.end).cmp(&(
                    &right.path,
                    right.span.start,
                    right.span.end,
                ))
            });
            found.push(Candidate {
                code: diagnostic.code().to_owned(),
                title: fix.title().to_owned(),
                applicability: fix.applicability(),
                path: path.clone(),
                line,
                column,
                edits,
            });
        }
    }
    found.sort_by(|left, right| sort_key(left).cmp(&sort_key(right)));
    found
}

fn sort_key(candidate: &Candidate) -> (&PathBuf, usize, usize, &str) {
    let first = &candidate.edits[0];
    (&first.path, first.span.start, first.span.end, candidate.title.as_str())
}
