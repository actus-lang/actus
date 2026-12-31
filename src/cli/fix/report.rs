use crate::cli::terminal_output::outln;
use crate::project::fix::{FixOutcome, ListedFix, display_path};

use crate::cli::reporting::{ExplainHint, TerminalSink};

/// Prints the human report of `actus fix` (REQ-CLI-0006, REQ-CLI-0011): the
/// fixes applied round by round, the diff of a dry run, the fixes left, the
/// summary, the diagnostics that remain on standard error as `actus check`
/// prints them, and last the changed files with their number of fixes.
pub(super) fn print_human_report(outcome: &FixOutcome, hint: &ExplainHint) {
    for round in &outcome.rounds {
        for fix in &round.fixes {
            let place = format!("{}:{}:{}", display_path(&fix.path), fix.line, fix.column);
            outln!("round {}: {} {place}: {}", round.round, fix.code, fix.title);
        }
    }
    if outcome.dry_run && !outcome.files.is_empty() {
        outln!("{}", outcome.diff().trim_end_matches('\n'));
    }
    print_listed(&outcome.review, "review fixes left (not applied):");
    print_listed(&outcome.unwritten, "not written (belongs to another package):");
    print_summary(outcome);
    print_remaining(outcome, hint);
    print_files(outcome);
}

fn print_listed(fixes: &[ListedFix], heading: &str) {
    if fixes.is_empty() {
        return;
    }
    outln!("{heading}");
    for fix in fixes {
        let place = format!("{}:{}:{}", display_path(&fix.path), fix.line, fix.column);
        let edit_place = fix.edits.first().map(|edit| display_path(&edit.path));
        let note = match (&fix.reason, edit_place) {
            (Some(reason), Some(file)) if file != display_path(&fix.path) => {
                format!(" (edit in {file}: {reason})")
            }
            (Some(reason), _) => format!(" ({reason})"),
            (None, _) => String::new(),
        };
        outln!("  {} {place}: {}{note}", fix.code, fix.title);
    }
}

fn print_summary(outcome: &FixOutcome) {
    let count = outcome.applied_count();
    let rounds = outcome.rounds.len();
    if count == 0 {
        outln!("no fixes to apply");
        return;
    }
    let verb = if outcome.dry_run { "would apply" } else { "applied" };
    outln!(
        "{verb} {count} {} in {rounds} {}",
        plural(count, "fix", "fixes"),
        plural(rounds, "round", "rounds")
    );
}

/// The failure of the command, then the diagnostics that remain, on standard
/// error, followed by the `actus explain` hint when something failed.
fn print_remaining(outcome: &FixOutcome, hint: &ExplainHint) {
    if let Some(failure) = &outcome.failure {
        crate::cli::terminal_output::errln!("error: {failure}");
    }
    let mut sink = TerminalSink::new(hint);
    for finding in &outcome.remaining.findings {
        sink.report(finding);
    }
    if outcome.failure.is_none() && outcome.remaining.success() {
        return;
    }
    hint.print_if_failed(outcome.status());
}

fn print_files(outcome: &FixOutcome) {
    if outcome.files.is_empty() {
        outln!("changed files: none");
        return;
    }
    outln!("{}", if outcome.dry_run { "files that would change:" } else { "changed files:" });
    for file in &outcome.files {
        let fixes = plural(file.fixes, "fix", "fixes");
        outln!("  {}: {} {fixes}", display_path(&file.path), file.fixes);
    }
}

const fn plural(count: usize, one: &'static str, many: &'static str) -> &'static str {
    if count == 1 { one } else { many }
}
