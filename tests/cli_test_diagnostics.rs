//! BUG-0185: `actus test` printed the diagnostic of a test file that does not
//! check behind a second `error:` (`error: ./tests/x.act: error[E1069] ...`).
//! It prints the diagnostic once, in the form `actus check` prints it.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A project named `report` with one `numbers` module and `files` written
/// relative to the project root.
fn project(label: &str, files: &[(&str, &str)]) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-test-diagnostics-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    let base = [
        ("Actus.toml", "[package]\nname = \"report\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n"),
        ("src/main.act", "import { open numbers };\nverb main() -> Int { return one() - 1; }\n"),
        ("src/numbers/numbers.act", "open one;\n"),
        ("src/numbers/one.act", "open verb one() -> Int { return 1; }\n"),
    ];
    for (path, source) in base.iter().chain(files) {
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

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// REQ-CLI-0031, BUG-0185
#[test]
fn a_test_file_that_does_not_check_is_reported_as_check_reports_it() {
    let root = project(
        "unknown-verb",
        &[("tests/x.act", "meta test\nverb broken() -> Int {\n    return nosuch(value: 1);\n}\n")],
    );
    let test = actus(&root, &["test"]);
    let check = actus(&root, &["check", "./tests/x.act"]);
    let (test_report, check_report) = (stderr(&test), stderr(&check));
    assert_eq!(test.status.code(), Some(1), "{test_report}");
    assert_eq!(check.status.code(), Some(1), "{check_report}");
    let diagnostic = check_report.lines().next().expect("check prints the diagnostic");
    assert!(diagnostic.contains("error[E1069]"), "{check_report}");
    assert_eq!(test_report.lines().next(), Some(diagnostic), "{test_report}");
    assert!(!test_report.contains("error: "), "{test_report}");
    assert!(test_report.contains("run `actus explain E1069`"), "{test_report}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-CLI-0031, BUG-0185
#[test]
fn a_module_test_that_does_not_load_is_reported_without_a_prefix() {
    let root = project(
        "module-load",
        &[(
            "src/numbers/tests/dup.act",
            "verb one() -> Int { return 2; }\nmeta test\nverb two() -> Int { return one() - 2; }\n",
        )],
    );
    let output = actus(&root, &["test"]);
    let report = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    let first = report.lines().next().unwrap_or_default();
    assert!(first.starts_with("./src/numbers/") && first.contains(": error[E1106]"), "{report}");
    assert!(!report.contains("cannot load module"), "{report}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-CLI-0031, BUG-0185
#[test]
fn a_test_layout_error_is_reported_without_a_prefix() {
    let root = project(
        "layout",
        &[("tests/nested/z.act", "meta test\nverb nested() -> Int { return 0; }\n")],
    );
    let output = actus(&root, &["test"]);
    let report = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert!(report.starts_with("./tests/nested/z.act: error[E1143]"), "{report}");
    let _ = fs::remove_dir_all(root);
}
