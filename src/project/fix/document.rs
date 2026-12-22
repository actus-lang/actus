use serde_json::{Value, json};

use super::display_path::display_path;
use super::outcome::{AppliedEdit, AppliedFix, ChangedFile, FixOutcome, ListedFix};

/// The version of the `fix` document. A field may be added without a new
/// version; one is never removed or renamed without it (ADR-0127).
const SCHEMA_VERSION: u32 = 1;

impl FixOutcome {
    /// The unified diff of every changed file, in path order (REQ-CLI-0004).
    pub(crate) fn diff(&self) -> String {
        self.files.iter().map(ChangedFile::diff).collect()
    }

    /// The `fix` document (REQ-CLI-0007): the rounds with the fixes they
    /// applied, the fixes left, the files changed, the diff of a dry run and
    /// the diagnostics that remain.
    pub(crate) fn document(&self) -> Value {
        json!({
            "schema_version": SCHEMA_VERSION,
            "command": "fix",
            "input": self.remaining.input,
            "strict": self.remaining.strict,
            "dry_run": self.dry_run,
            "success": self.status() == 0,
            "error": self.failure.as_ref().map(ToString::to_string),
            "rounds": self.rounds.iter().map(|round| json!({
                "round": round.round,
                "fixes": round.fixes.iter().map(applied_json).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "review_fixes": self.review.iter().map(listed_json).collect::<Vec<_>>(),
            "unwritten_fixes": self.unwritten.iter().map(listed_json).collect::<Vec<_>>(),
            "files_changed": self.files.iter().map(|file| json!({
                "source_path": file.path.display().to_string(),
                "fixes": file.fixes,
            })).collect::<Vec<_>>(),
            "diff": self.dry_run.then(|| self.diff()),
            "diagnostics": self.remaining.document()["diagnostics"],
        })
    }
}

impl ChangedFile {
    /// The unified diff of this file, or empty when it did not change.
    pub(crate) fn diff(&self) -> String {
        super::diff::unified_diff(&display_path(&self.path), &self.original, &self.fixed)
    }
}

fn applied_json(fix: &AppliedFix) -> Value {
    json!({
        "code": fix.code,
        "title": fix.title,
        "source_path": fix.path.display().to_string(),
        "line": fix.line,
        "column": fix.column,
        "edits": fix.edits.iter().map(edit_json).collect::<Vec<_>>(),
    })
}

fn listed_json(fix: &ListedFix) -> Value {
    json!({
        "code": fix.code,
        "title": fix.title,
        "source_path": fix.path.display().to_string(),
        "line": fix.line,
        "column": fix.column,
        "reason": fix.reason,
        "edits": fix.edits.iter().map(edit_json).collect::<Vec<_>>(),
    })
}

fn edit_json(edit: &AppliedEdit) -> Value {
    json!({
        "source_path": edit.path.display().to_string(),
        "span": { "start": edit.span.start, "end": edit.span.end },
        "replacement": edit.replacement,
    })
}
