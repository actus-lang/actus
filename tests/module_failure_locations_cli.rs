//! Bugs #61 and #70: a failure about a whole module file is reported at that
//! file, as `<file>: error[E####]: message`, never at an invented `1:1` of the
//! importing file. A facade that opens a missing sibling is reported at its
//! `open` line.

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

fn project(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-file-failure-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let base: [(&str, &[u8]); 2] = [
        (
            "Actus.toml",
            b"[package]\nname = \"failure\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
        ),
        ("src/main.act", b"import shapes;\n\nverb main() {\n}\n"),
    ];
    for (path, content) in
        base.iter().filter(|base| !files.iter().any(|f| f.0 == base.0)).chain(files)
    {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

fn run(root: &Path, arguments: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus");
    (output.status.success(), String::from_utf8_lossy(&output.stderr).replace('\\', "/"))
}

/// The first line of stderr, which holds the one diagnostic of the run.
fn first_line(stderr: &str) -> &str {
    stderr.lines().next().unwrap_or_default()
}

#[test]
fn a_facade_that_opens_a_missing_sibling_is_reported_at_its_open_line() {
    let root = project("unknown-sibling", &[("src/shapes/shapes.act", b"\nopen circle;\n")]);
    for command in ["check", "build"] {
        let (success, stderr) = run(&root, &[command]);
        let line = first_line(&stderr);
        assert!(!success, "{command}: {stderr}");
        assert!(line.contains("src/shapes/shapes.act: error[E1104] at 2:1: "), "{command}: {line}");
        assert!(!line.contains("main.act"), "{command}: {line}");
    }
}

#[test]
fn a_facade_that_opens_an_existing_sibling_is_accepted() {
    let root = project(
        "known-sibling",
        &[
            ("src/shapes/shapes.act", b"open circle;\n"),
            ("src/shapes/circle.act", b"open verb area() -> Int {\n    return 1;\n}\n"),
        ],
    );
    let (success, stderr) = run(&root, &["check"]);
    assert!(success, "{stderr}");
}

#[test]
fn a_missing_facade_is_reported_at_the_importing_file_without_a_position() {
    let root = project("missing-facade", &[]);
    let (success, stderr) = run(&root, &["check"]);
    let line = first_line(&stderr);
    assert!(!success, "{stderr}");
    assert!(line.contains("src/main.act: error[E1101]: module `shapes` is missing"), "{line}");
    assert!(!line.contains(" at 1:1"), "{line}");
}

#[test]
fn a_module_that_is_both_file_and_directory_is_reported_at_the_importing_file() {
    let root = project(
        "ambiguous",
        &[
            ("src/shapes/shapes.act", b"open verb a() -> Int { return 1; }\n"),
            ("src/shapes.act", b"open verb b() -> Int { return 1; }\n"),
        ],
    );
    let (success, stderr) = run(&root, &["check"]);
    let line = first_line(&stderr);
    assert!(!success, "{stderr}");
    assert!(line.contains("src/main.act: error[E1102]: module `shapes` has both"), "{line}");
    assert!(!line.contains(" at 1:1"), "{line}");
}

#[test]
fn an_unreadable_sibling_is_reported_at_that_file() {
    let root = project(
        "unreadable",
        &[("src/shapes/shapes.act", b"open circle;\n"), ("src/shapes/circle.act", b"\xff\xfe bad")],
    );
    let (success, stderr) = run(&root, &["check"]);
    let line = first_line(&stderr);
    assert!(!success, "{stderr}");
    assert!(
        line.contains("src/shapes/circle.act: error[E1105]: cannot read module source"),
        "{line}"
    );
    assert!(!line.contains(" at 1:1"), "{line}");
    assert!(!line.contains("main.act: error"), "{line}");
}

#[test]
fn a_test_layout_failure_is_reported_at_its_path_without_a_position() {
    let root = project(
        "test-layout",
        &[
            ("src/shapes/shapes.act", b"open verb a() -> Int { return 1; }\n"),
            ("src/tests/case.act", b"meta test\nverb rooted() -> Int { return 0; }\n"),
        ],
    );
    let (success, stderr) = run(&root, &["test"]);
    let line = first_line(&stderr);
    assert!(!success, "{stderr}");
    assert!(line.contains("src/tests: error[E1143]: invalid test layout"), "{line}");
    assert!(!line.contains(" at 1:1"), "{line}");
}
