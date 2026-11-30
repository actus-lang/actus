//! Bug #72: a lockfile failure is reported with its code on `Actus.lock`, in
//! `check` and in `actus lock` alike, never on `Actus.toml` and never without
//! a code.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-lock-report-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"lock-report\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("src/main.act"), "verb main() {\n}\n").expect("write entry");
    root
}

fn run(root: &Path, arguments: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus");
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

const STALE_LOCK: &str = "lockfile_version = 3\nruntime = \"core\"\n[[package]]\nname = \"extra\"\nversion = \"1.0.0\"\n";

#[test]
fn check_reports_a_stale_lockfile_on_the_lockfile() {
    let root = project("stale-check");
    fs::write(root.join("Actus.lock"), STALE_LOCK).expect("write lockfile");
    let (success, stderr) = run(&root, &["check"]);
    assert!(!success, "{stderr}");
    assert!(stderr.contains("Actus.lock: error[E1800]: Actus.lock is out of date"), "{stderr}");
    assert!(!stderr.contains("Actus.toml: error"), "{stderr}");
}

#[test]
fn check_reports_a_malformed_lockfile_at_the_offending_place() {
    let root = project("malformed-check");
    fs::write(root.join("Actus.lock"), "not toml [[").expect("write lockfile");
    let (success, stderr) = run(&root, &["check"]);
    assert!(!success, "{stderr}");
    assert!(
        stderr.contains("Actus.lock: error[E1800] at 1:5: cannot parse Actus.lock: "),
        "{stderr}"
    );
    assert!(!stderr.contains("Actus.toml: error"), "{stderr}");
}

#[test]
fn lock_check_reports_a_stale_lockfile_with_its_code() {
    let root = project("stale-lock");
    fs::write(root.join("Actus.lock"), STALE_LOCK).expect("write lockfile");
    let (success, stderr) = run(&root, &["lock", "--check"]);
    assert!(!success, "{stderr}");
    assert!(stderr.contains("Actus.lock: error[E1800]: Actus.lock is out of date"), "{stderr}");
    assert!(!stderr.starts_with("error: "), "{stderr}");
}

#[test]
fn lock_check_reports_a_missing_lockfile_on_the_lockfile() {
    let root = project("missing-lock");
    let (success, stderr) = run(&root, &["lock", "--check"]);
    assert!(!success, "{stderr}");
    assert!(stderr.contains("Actus.lock: error[E1800]: cannot read "), "{stderr}");
}

#[test]
fn lock_reports_a_lockfile_that_cannot_be_written_on_the_lockfile() {
    let root = project("unwritable-lock");
    fs::create_dir(root.join("Actus.lock")).expect("block the lockfile path");
    let (success, stderr) = run(&root, &["lock"]);
    assert!(!success, "{stderr}");
    assert!(stderr.contains("Actus.lock: error[E1800]: cannot write "), "{stderr}");
}

#[test]
fn lock_reports_a_broken_manifest_on_the_manifest_with_its_code() {
    let root = project("broken-manifest");
    fs::write(root.join("Actus.toml"), "[package\n").expect("write manifest");
    let (success, stderr) = run(&root, &["lock"]);
    assert!(!success, "{stderr}");
    assert!(
        stderr.contains("Actus.toml: error[E1800] at 1:9: cannot parse the manifest"),
        "{stderr}"
    );
}

#[test]
fn lock_without_a_manifest_reports_its_code_and_no_file() {
    let root = std::env::temp_dir().join(format!("actus-lock-report-empty-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create empty directory");
    let (success, stderr) = run(&root, &["lock"]);
    assert!(!success, "{stderr}");
    assert!(stderr.starts_with("error[E1800]: cannot find `Actus.toml`"), "{stderr}");
}

#[test]
fn lock_then_lock_check_accepts_a_current_lockfile() {
    let root = project("current-lock");
    let (success, stderr) = run(&root, &["lock"]);
    assert!(success, "{stderr}");
    let (success, stderr) = run(&root, &["lock", "--check"]);
    assert!(success, "{stderr}");
    let (success, stderr) = run(&root, &["check"]);
    assert!(success, "{stderr}");
}
