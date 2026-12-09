//! BUG-0186: `actus test --file <path>` with a path that does not exist or is
//! not a test file of the project selected nothing and still reported
//! `test result: ok. 0 passed`. It is a usage error that names the path and
//! says why; a `--file` that names a test file keeps selecting it.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A project with a `numbers` module that has one module test, and one
/// project test in `tests/a.act`.
fn project(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-test-file-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    let files = [
        ("Actus.toml", "[package]\nname = \"select\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n"),
        ("src/main.act", "import { open numbers };\nverb main() -> Int { return one() - 1; }\n"),
        ("src/numbers/numbers.act", "open one;\n"),
        ("src/numbers/one.act", "open verb one() -> Int { return 1; }\n"),
        (
            "src/numbers/tests/one.act",
            "meta test\nverb one_is_one() -> Int { return one() - 1; }\n",
        ),
        ("tests/a.act", "meta test\nverb project_alpha() -> Int { return 0; }\n"),
    ];
    for (path, source) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, source).expect("write fixture file");
    }
    root
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

/// Runs `actus test --list --file <file>` and returns its exit status, standard
/// output and standard error.
fn list_file(root: &Path, file: &str) -> (Option<i32>, String, String) {
    let output = actus(root, &["test", "--list", "--file", file]);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// REQ-CLI-0032, BUG-0186
#[test]
fn a_file_that_does_not_exist_is_a_usage_error() {
    let root = project("missing");
    let (status, stdout, stderr) = list_file(&root, "tests/nosuch.act");
    assert_eq!(status, Some(2), "{stdout}{stderr}");
    assert!(stderr.starts_with("error: `--file tests/nosuch.act` selects no test"), "{stderr}");
    assert!(stderr.contains("`tests/nosuch.act` does not exist"), "{stderr}");
    assert!(stdout.is_empty(), "nothing runs: {stdout}");
    let (status, _, stderr) = list_file(&root, "nosuch");
    assert_eq!(status, Some(2), "{stderr}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-CLI-0032, BUG-0186
#[test]
fn a_file_outside_the_project_is_a_usage_error() {
    let root = project("outside");
    let outside = root.with_extension("act");
    fs::write(&outside, "meta test\nverb outside() -> Int { return 0; }\n").expect("write");
    let path = outside.to_string_lossy().into_owned();
    let (status, stdout, stderr) = list_file(&root, &path);
    assert_eq!(status, Some(2), "{stdout}{stderr}");
    assert!(stderr.contains(&format!("`{path}` is outside the project")), "{stderr}");
    let _ = fs::remove_file(outside);
    let _ = fs::remove_dir_all(root);
}

/// REQ-CLI-0032, BUG-0186
#[test]
fn a_project_file_that_is_not_a_test_file_is_a_usage_error() {
    let root = project("not-a-test");
    for file in ["src/numbers/one.act", "Actus.toml"] {
        let (status, stdout, stderr) = list_file(&root, file);
        assert_eq!(status, Some(2), "{file}: {stdout}{stderr}");
        assert!(stderr.contains(&format!("`{file}` is not a test file")), "{stderr}");
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-CLI-0032, BUG-0186
#[test]
fn a_test_file_is_selected_however_its_path_is_written() {
    let root = project("valid");
    let absolute = root.join("tests/a.act").to_string_lossy().into_owned();
    for file in ["tests/a.act", "./tests/a.act", absolute.as_str()] {
        let (status, stdout, stderr) = list_file(&root, file);
        assert_eq!(status, Some(0), "{file}: {stderr}");
        assert!(stdout.contains("tests::project_alpha"), "{file}: {stdout}");
        assert!(!stdout.contains("numbers::one_is_one"), "{file}: {stdout}");
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-CLI-0032, BUG-0186
#[test]
fn a_file_substring_still_selects_its_test_files() {
    let root = project("substring");
    let (status, stdout, stderr) = list_file(&root, "numbers/tests");
    assert_eq!(status, Some(0), "{stderr}");
    assert!(stdout.contains("numbers::one_is_one"), "{stdout}");
    assert!(!stdout.contains("tests::project_alpha"), "{stdout}");
    let output = actus(&root, &["test", "--file", "src/numbers/tests/one.act", "--exact"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "{stdout}");
    let _ = fs::remove_dir_all(root);
}
