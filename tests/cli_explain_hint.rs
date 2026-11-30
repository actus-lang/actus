//! The closing line of a failed `check`, `build`, `run` or `test` report names
//! `actus explain` for the first code of the report (ADR-0123). It is absent
//! from successes, usage errors, failures without a code and every
//! machine-readable output (ADR-0127).

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str =
    "[package]\nname = \"hinted\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const EMPTY_MAIN: &str = "verb main() {\n}\n";
const SYNTAX_ERROR_MAIN: &str = "verb main() { let x = missing; }\n";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-explain-hint-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let defaults = [("Actus.toml", MANIFEST), ("src/main.act", EMPTY_MAIN)];
    for (path, content) in
        defaults.iter().filter(|default| !files.iter().any(|f| f.0 == default.0)).chain(files)
    {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

fn run(root: &PathBuf, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn hint(code: &str) -> String {
    format!("For more information about an error, run `actus explain {code}`.")
}

/// Asserts that the hint for `code` is the last line of `stderr` and the only one.
fn assert_ends_with_hint(stderr: &str, code: &str) {
    assert_eq!(stderr.lines().last(), Some(hint(code).as_str()), "stderr: {stderr}");
    assert_eq!(stderr.matches("For more information").count(), 1, "stderr: {stderr}");
}

/// A source with more than 600 code lines and an undocumented verb, which
/// `check --strict` reports as E1851 and then E1840.
fn oversized_source() -> String {
    let mut source = (0..610)
        .map(|index| format!("open const FILLER_{index}: Int = {index};\n"))
        .collect::<String>();
    source.push_str("verb main() { }\n");
    source
}

#[test]
fn a_failing_check_names_the_first_code_of_its_report_on_the_last_line() {
    let root = project("check-two-codes", &[("src/main.act", &oversized_source())]);
    let output = run(&root, &["check", "--strict"]);
    let stderr = stderr(&output);
    assert_eq!(output.status.code(), Some(1));
    let (first, second) = (stderr.find("error[E1851]"), stderr.find("error[E1840]"));
    assert!(first.is_some() && second.is_some() && first < second, "stderr: {stderr}");
    assert_ends_with_hint(&stderr, "E1851");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_strict_finding_gets_the_hint() {
    let root = project("check-strict", &[]);
    let output = run(&root, &["check", "--strict"]);
    let stderr = stderr(&output);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("error[E1840]"), "stderr: {stderr}");
    assert_ends_with_hint(&stderr, "E1840");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_failing_check_prints_the_hint_on_standard_error_only() {
    let root = project("check-streams", &[("src/main.act", SYNTAX_ERROR_MAIN)]);
    let output = run(&root, &["check"]);
    assert_eq!(output.stdout, b"", "standard output stays empty");
    assert_ends_with_hint(&stderr(&output), "E0003");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_failing_build_names_the_first_code() {
    let root = project("build", &[("src/main.act", SYNTAX_ERROR_MAIN)]);
    let output = run(&root, &["build"]);
    assert_eq!(output.status.code(), Some(1));
    assert_ends_with_hint(&stderr(&output), "E0003");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_run_that_does_not_compile_names_the_first_code() {
    let root = project("run-compile", &[("src/main.act", SYNTAX_ERROR_MAIN)]);
    let output = run(&root, &["run"]);
    assert_eq!(output.status.code(), Some(1));
    assert_ends_with_hint(&stderr(&output), "E0003");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_test_file_that_does_not_compile_names_the_first_code() {
    let root = project(
        "test-compile",
        &[("tests/broken.act", "meta test\nverb broken() -> Int { return missing_name; }\n")],
    );
    let output = run(&root, &["test"]);
    let stderr = stderr(&output);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("error[E1003]"), "stderr: {stderr}");
    assert_ends_with_hint(&stderr, "E1003");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_passing_check_prints_no_hint() {
    let root = project("check-pass", &[]);
    let output = run(&root, &["check"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stderr(&output), "");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn check_json_keeps_standard_error_empty_on_failure() {
    let root = project("check-json", &[("src/main.act", SYNTAX_ERROR_MAIN)]);
    let output = run(&root, &["check", "--format", "json"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stderr(&output), "");
    let document: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("one JSON document");
    assert_eq!(document["success"], false);
    assert!(!String::from_utf8_lossy(&output.stdout).contains("For more information"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_usage_error_prints_no_hint() {
    let root = project("usage", &[]);
    let output = run(&root, &["check", "--no-such-option"]);
    let stderr = stderr(&output);
    assert_eq!(output.status.code(), Some(2));
    assert!(!stderr.contains("actus explain"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn a_program_that_exits_non_zero_under_run_prints_no_hint() {
    let root = project("run-exit", &[("src/main.act", "verb main() -> Int { return 3; }\n")]);
    let output = run(&root, &["run"]);
    let stderr = stderr(&output);
    assert_eq!(output.status.code(), Some(3), "stderr: {stderr}");
    assert!(!stderr.contains("actus explain"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn a_failing_test_without_a_diagnostic_prints_no_hint() {
    let root = project(
        "test-exit",
        &[("tests/fails.act", "meta test\nverb fails() -> Int { return 1; }\n")],
    );
    let output = run(&root, &["test"]);
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(output.status.code(), Some(1), "stdout: {stdout}");
    assert!(stdout.contains("0 passed; 1 failed"), "stdout: {stdout}");
    assert!(!stderr(&output).contains("actus explain"), "stderr: {}", stderr(&output));
    let _ = fs::remove_dir_all(root);
}
