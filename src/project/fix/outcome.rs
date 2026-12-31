use std::path::PathBuf;

use crate::configuration::LoadPolicy;
use crate::lexer::SourceSpan;
use crate::project::check::{CheckOutcome, ConformanceMode};

/// What to fix: the same input and mode as `actus check`, and whether to
/// leave the files alone and report the diff (REQ-CLI-0001, REQ-CLI-0004).
#[derive(Debug)]
pub(crate) struct FixRequest {
    pub(crate) input: Option<String>,
    pub(crate) mode: ConformanceMode,
    pub(crate) dry_run: bool,
    pub(crate) policy: LoadPolicy,
}

/// One edit of an applied fix, in the text of the round that applied it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AppliedEdit {
    pub(crate) path: PathBuf,
    pub(crate) span: SourceSpan,
    pub(crate) replacement: String,
}

/// A fix that a round applied, with the diagnostic it belongs to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AppliedFix {
    pub(crate) code: String,
    pub(crate) title: String,
    /// The file and terminal position of the diagnostic.
    pub(crate) path: PathBuf,
    pub(crate) line: usize,
    pub(crate) column: usize,
    pub(crate) edits: Vec<AppliedEdit>,
}

/// One round that applied at least one fix.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FixRound {
    pub(crate) round: usize,
    pub(crate) fixes: Vec<AppliedFix>,
}

/// A source that changed: its text before the first round and after the
/// last, and how many fixes touched it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ChangedFile {
    /// The path as the diagnostics spell it.
    pub(crate) path: PathBuf,
    /// The canonical path the file is written to.
    pub(crate) target: PathBuf,
    pub(crate) original: String,
    pub(crate) fixed: String,
    pub(crate) fixes: usize,
}

/// A fix that was left: a `review` fix, or a safe fix of a source the command
/// does not write (`reason`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ListedFix {
    pub(crate) code: String,
    pub(crate) title: String,
    pub(crate) path: PathBuf,
    pub(crate) line: usize,
    pub(crate) column: usize,
    pub(crate) reason: Option<String>,
    pub(crate) edits: Vec<AppliedEdit>,
}

/// Why the command stopped with nothing written, or written in part.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum FixFailure {
    /// The rounds did not end within the bound (REQ-CLI-0002).
    RoundLimit { rounds: usize },
    /// A round could not be applied; nothing was written (REQ-CLI-0003).
    Internal(String),
    /// A file could not be written (REQ-CLI-0003).
    Write(String),
}

impl std::fmt::Display for FixFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RoundLimit { rounds } => {
                write!(
                    formatter,
                    "the fixes did not settle after {rounds} rounds; nothing was written"
                )
            }
            Self::Internal(message) => write!(formatter, "{message}; nothing was written"),
            Self::Write(message) => formatter.write_str(message),
        }
    }
}

/// The result of `actus fix`, independent of how it is shown.
#[derive(Debug)]
pub(crate) struct FixOutcome {
    pub(crate) dry_run: bool,
    /// The rounds that applied fixes, in order.
    pub(crate) rounds: Vec<FixRound>,
    /// The changed sources in path order; empty after a failure before the
    /// write.
    pub(crate) files: Vec<ChangedFile>,
    pub(crate) review: Vec<ListedFix>,
    pub(crate) unwritten: Vec<ListedFix>,
    /// The check of the program after the last round.
    pub(crate) remaining: CheckOutcome,
    pub(crate) failure: Option<FixFailure>,
}

impl FixOutcome {
    /// The exit status (REQ-CLI-0006): `0` when no diagnostic remains.
    pub(crate) const fn status(&self) -> i32 {
        if self.failure.is_some() { 1 } else { self.remaining.status }
    }

    /// The number of fixes applied.
    pub(crate) fn applied_count(&self) -> usize {
        self.rounds.iter().map(|round| round.fixes.len()).sum()
    }
}
