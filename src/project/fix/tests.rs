use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::diagnostics::{
    Diagnostic, DiagnosticFix, FixApplicability, FixEdit, STRICT_DOCUMENTATION_MISSING,
};
use crate::lexer::SourceSpan;
use crate::project::check::{
    CheckOutcome, Finding, FindingOrigin, ProjectSourceRoots, SourceOverlay,
};

use super::atomic_write::write_atomically;
use super::diff::unified_diff;
use super::outcome::FixFailure;
use super::round_plan::plan_round;
use super::rounds::run_rounds;
use super::run::finish;
use super::source_scope::{Refusal, writable_source};
use super::texts::FileTexts;

/// A directory unique to this test (bugs #142, #148, #149).
fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-project-fix-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create the directory");
    fs::canonicalize(&root).expect("canonical directory")
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("create the parent");
    fs::write(path, text).expect("write the file");
}

fn roots(project: &Path, foreign: &[&Path]) -> ProjectSourceRoots {
    ProjectSourceRoots {
        project_root: project.to_path_buf(),
        foreign_roots: foreign.iter().map(|path| path.to_path_buf()).collect(),
    }
}

fn edit(path: Option<&Path>, start: usize, end: usize, text: &str) -> FixEdit {
    FixEdit::new(path.map(|path| path.display().to_string()), SourceSpan::new(start, end), text)
}

/// A located finding in `path` with one safe fix of `edits`.
fn finding(path: &Path, source: &str, title: &str, edits: Vec<FixEdit>) -> Finding {
    let fix = DiagnosticFix::new(title, FixApplicability::Safe, edits).expect("a valid fix");
    let diagnostic =
        Diagnostic::error(STRICT_DOCUMENTATION_MISSING, SourceSpan::new(0, 0), "synthetic")
            .with_fix(fix);
    Finding::located(path, source, diagnostic, FindingOrigin::Source)
}

fn outcome(findings: Vec<Finding>) -> CheckOutcome {
    let status = i32::from(!findings.is_empty());
    CheckOutcome { status, input: "synthetic".to_owned(), strict: false, findings }
}

/// The text of `path` as the check sees it: the overlay, or the disk.
fn current(path: &Path, overlays: &[SourceOverlay]) -> String {
    overlays.iter().find(|overlay| overlay.path == path).map_or_else(
        || fs::read_to_string(path).expect("read"),
        |overlay| overlay.content.as_ref().expect("text").clone(),
    )
}

/// REQ-CLI-0002
#[test]
fn rounds_that_never_settle_end_at_the_bound_as_a_failure() {
    let project = scratch("bound");
    let file = project.join("a.act");
    write(&file, "a\n");
    let mut check = |overlays: Vec<SourceOverlay>| {
        let text = current(&file, &overlays);
        let replacement = if text.starts_with('a') { "b" } else { "a" };
        outcome(vec![finding(&file, &text, "toggle", vec![edit(None, 0, 1, replacement)])])
    };
    let end = run_rounds(&mut check, &roots(&project, &[]), 4);
    assert_eq!(end.failure, Some(FixFailure::RoundLimit { rounds: 4 }));
    assert_eq!(end.rounds.len(), 4);
    let outcome = finish(false, end);
    assert!(outcome.files.is_empty(), "a failed run reports and writes no file");
    assert_eq!(fs::read_to_string(&file).expect("read"), "a\n");
    assert_eq!(outcome.status(), 1);
}

/// REQ-CLI-0002
#[test]
fn a_round_that_changes_no_text_ends_the_rounds() {
    let project = scratch("no-change");
    let file = project.join("a.act");
    write(&file, "a\n");
    let mut check = |overlays: Vec<SourceOverlay>| {
        let text = current(&file, &overlays);
        outcome(vec![finding(&file, &text, "same", vec![edit(None, 0, 1, "a")])])
    };
    let end = run_rounds(&mut check, &roots(&project, &[]), 1000);
    assert_eq!(end.failure, None);
    assert!(end.rounds.is_empty());
}

/// REQ-CLI-0003
#[test]
fn nothing_is_written_when_a_later_round_fails() {
    let project = scratch("internal");
    let file = project.join("a.act");
    write(&file, "a\n");
    let mut check = |overlays: Vec<SourceOverlay>| {
        let text = current(&file, &overlays);
        let fix =
            if text.starts_with('a') { edit(None, 0, 1, "b") } else { edit(None, 90, 91, "c") };
        outcome(vec![finding(&file, &text, "fix", vec![fix])])
    };
    let end = run_rounds(&mut check, &roots(&project, &[]), 1000);
    assert!(matches!(end.failure, Some(FixFailure::Internal(_))), "{:?}", end.failure);
    let outcome = finish(false, end);
    assert_eq!(fs::read_to_string(&file).expect("read"), "a\n", "the first round is not written");
    assert_eq!(outcome.status(), 1);
}

/// REQ-CLI-0003
#[test]
fn each_changed_file_is_replaced_once_and_leaves_no_temporary_file() {
    let project = scratch("replace");
    let file = project.join("a.act");
    write(&file, "a\n");
    let mut check = |overlays: Vec<SourceOverlay>| {
        let text = current(&file, &overlays);
        if text.starts_with('a') {
            outcome(vec![finding(&file, &text, "fix", vec![edit(None, 0, 1, "b")])])
        } else {
            outcome(Vec::new())
        }
    };
    let end = run_rounds(&mut check, &roots(&project, &[]), 1000);
    assert_eq!(fs::read_to_string(&file).expect("read"), "a\n", "the rounds write nothing");
    let outcome = finish(false, end);
    assert_eq!(fs::read_to_string(&file).expect("read"), "b\n");
    assert_eq!(outcome.files[0].fixes, 1);
    assert_eq!(fs::read_dir(&project).expect("list").count(), 1, "no temporary file is left");
}

/// REQ-CLI-0003
#[test]
fn a_failed_replacement_keeps_the_old_file_and_removes_the_temporary_file() {
    let project = scratch("atomic-failure");
    let target = project.join("directory");
    fs::create_dir(&target).expect("a directory where a file is expected");
    assert!(write_atomically(&target, "text").is_err());
    let names: Vec<_> = fs::read_dir(&project).expect("list").collect();
    assert_eq!(names.len(), 1, "only the directory is left");
}

/// REQ-CLI-0004
#[test]
fn the_dry_run_writes_nothing_and_has_a_diff() {
    let project = scratch("dry-run");
    let file = project.join("a.act");
    write(&file, "a\n");
    let mut check = |overlays: Vec<SourceOverlay>| {
        let text = current(&file, &overlays);
        if text.starts_with('a') {
            outcome(vec![finding(&file, &text, "fix", vec![edit(None, 0, 1, "b")])])
        } else {
            outcome(Vec::new())
        }
    };
    let end = run_rounds(&mut check, &roots(&project, &[]), 1000);
    let outcome = finish(true, end);
    assert_eq!(fs::read_to_string(&file).expect("read"), "a\n");
    assert_eq!(outcome.files.len(), 1);
    assert!(outcome.diff().ends_with("@@ -1,1 +1,1 @@\n-a\n+b\n"), "{}", outcome.diff());
}

/// REQ-CLI-0004
#[test]
fn a_diff_has_hunks_with_three_lines_of_context() {
    let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n";
    let new = "1\n2\nthree\n4\n5\n6\n7\n8\n9\n10\n11\ntwelve\n";
    let expected = "--- a/f\n+++ b/f\n@@ -1,6 +1,6 @@\n 1\n 2\n-3\n+three\n 4\n 5\n 6\n@@ -9,4 +9,4 @@\n 9\n 10\n 11\n-12\n+twelve\n";
    assert_eq!(unified_diff("f", old, new), expected);
}

/// REQ-CLI-0004
#[test]
fn a_diff_joins_changes_whose_contexts_meet_and_marks_a_missing_final_newline() {
    assert_eq!(unified_diff("f", "a\nb\n", "a\nb\n"), "");
    let expected =
        "--- a/f\n+++ b/f\n@@ -1,3 +1,4 @@\n a\n+x\n b\n-c\n\\ No newline at end of file\n+c\n";
    assert_eq!(unified_diff("f", "a\nb\nc", "a\nx\nb\nc\n"), expected);
}

/// REQ-CLI-0005, REQ-CLI-0010
#[test]
fn only_act_sources_inside_the_project_and_outside_dependencies_are_writable() {
    let project = scratch("scope");
    let dependency = project.join("vendor/dep/src");
    write(&project.join("src/main.act"), "");
    write(&project.join("Actus.toml"), "");
    write(&project.join("Actus.lock"), "");
    write(&dependency.join("dep.act"), "");
    let outside = scratch("scope-outside").join("other.act");
    write(&outside, "");
    let roots = roots(&project, &[&dependency]);
    assert_eq!(
        writable_source(&roots, &project.join("src/main.act")).as_deref(),
        Ok(project.join("src/main.act").as_path())
    );
    assert_eq!(writable_source(&roots, &project.join("Actus.toml")), Err(Refusal::NotASource));
    assert_eq!(writable_source(&roots, &project.join("Actus.lock")), Err(Refusal::NotASource));
    assert_eq!(writable_source(&roots, &project.join("src/new.act")), Err(Refusal::NotASource));
    assert_eq!(writable_source(&roots, &outside), Err(Refusal::OutsideProject));
    assert_eq!(writable_source(&roots, &dependency.join("dep.act")), Err(Refusal::ForeignPackage));
}

/// REQ-CLI-0002
#[test]
fn the_plan_takes_fixes_in_path_and_position_order_whatever_the_report_order() {
    let project = scratch("order");
    let (first, second) = (project.join("a.act"), project.join("b.act"));
    write(&first, "aaaa\n");
    write(&second, "bbbb\n");
    let reported = |findings: Vec<Finding>| {
        let mut texts = FileTexts::default();
        let plan = plan_round(&outcome(findings), &roots(&project, &[]), &mut texts).expect("plan");
        plan.chosen.iter().map(|chosen| chosen.candidate.title.clone()).collect::<Vec<_>>()
    };
    let make = || {
        vec![
            finding(&second, "bbbb\n", "second", vec![edit(None, 0, 1, "x")]),
            finding(&first, "aaaa\n", "first-late", vec![edit(None, 2, 3, "x")]),
            finding(&first, "aaaa\n", "first-early", vec![edit(None, 0, 1, "x")]),
        ]
    };
    let mut reversed = make();
    reversed.reverse();
    let expected = vec!["first-early", "first-late", "second"];
    assert_eq!(reported(make()), expected);
    assert_eq!(reported(reversed), expected);
}

/// REQ-CLI-0002
#[test]
fn a_fix_that_overlaps_an_earlier_one_in_the_round_waits_for_the_next_round() {
    let project = scratch("overlap");
    let file = project.join("a.act");
    write(&file, "aaaa\n");
    let findings = vec![
        finding(&file, "aaaa\n", "wide", vec![edit(None, 0, 3, "x")]),
        finding(&file, "aaaa\n", "inside", vec![edit(None, 1, 2, "y")]),
        finding(&file, "aaaa\n", "insert", vec![edit(None, 3, 3, "z")]),
        finding(&file, "aaaa\n", "same-insert", vec![edit(None, 3, 3, "w")]),
    ];
    let mut texts = FileTexts::default();
    let plan = plan_round(&outcome(findings), &roots(&project, &[]), &mut texts).expect("plan");
    let titles: Vec<_> = plan.chosen.iter().map(|chosen| chosen.candidate.title.as_str()).collect();
    assert_eq!(titles, vec!["wide", "insert"]);
}

/// REQ-CLI-0008, REQ-CLI-0010
#[test]
fn a_fix_with_an_edit_in_a_source_that_is_not_written_is_applied_in_no_place() {
    let project = scratch("all-or-none");
    let dependency = project.join("vendor/src");
    let (own, foreign) = (project.join("a.act"), dependency.join("d.act"));
    write(&own, "aaaa\n");
    write(&foreign, "dddd\n");
    let split = finding(
        &own,
        "aaaa\n",
        "both",
        vec![edit(None, 0, 1, "x"), edit(Some(&foreign), 0, 1, "y")],
    );
    let mut texts = FileTexts::default();
    let plan = plan_round(&outcome(vec![split]), &roots(&project, &[&dependency]), &mut texts)
        .expect("plan");
    assert!(plan.chosen.is_empty());
    assert_eq!(plan.unwritten.len(), 1);
    assert_eq!(plan.unwritten[0].reason.as_deref(), Some("belongs to another package"));
    assert_eq!(fs::read_to_string(&own).expect("read"), "aaaa\n");
}

/// REQ-CLI-0008
#[test]
fn a_fix_with_edits_in_two_files_is_applied_in_both_places() {
    let project = scratch("two-files");
    let (first, second) = (project.join("a.act"), project.join("b.act"));
    write(&first, "aaaa\n");
    write(&second, "bbbb\n");
    let mut check = |overlays: Vec<SourceOverlay>| {
        let text = current(&first, &overlays);
        if text.starts_with('a') {
            let both = vec![edit(None, 0, 1, "x"), edit(Some(&second), 0, 1, "y")];
            outcome(vec![finding(&first, &text, "both", both)])
        } else {
            outcome(Vec::new())
        }
    };
    let end = run_rounds(&mut check, &roots(&project, &[]), 1000);
    let outcome = finish(false, end);
    assert_eq!(fs::read_to_string(&first).expect("read"), "xaaa\n");
    assert_eq!(fs::read_to_string(&second).expect("read"), "ybbb\n");
    assert_eq!(outcome.files.iter().map(|file| file.fixes).collect::<Vec<_>>(), vec![1, 1]);
}

/// BUG-0170
#[cfg(windows)]
#[test]
fn a_displayed_path_uses_the_forward_slash_on_windows() {
    let shown = super::display_path::display_path(Path::new("src\\main.act"));
    assert_eq!(shown, "src/main.act");
}
