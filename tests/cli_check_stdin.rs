//! `actus check --stdin-path <path>` (ADR-0127): standard input is the text of
//! one `.act` file for one check. The overlay replaces the file for module
//! resolution, diagnostics and strict checks; nothing is written to disk.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// The path in a JSON string field, compared by component so that `/` and the
/// Windows `\` separator are the same.
fn path_in(value: &Value) -> &Path {
    Path::new(value.as_str().expect("a path string"))
}

const MANIFEST: &str =
    "[package]\nname = \"overlaid\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const VALID_MAIN: &str = "import shapes;\n\nverb main() {\n}\n";
const BROKEN_MAIN: &str = "import shapes;\n\nverb main() -> Int {\n    return missing;\n}\n";
const MOVED_BUFFER: &str = "verb finish(dat data: Buffer) {\n    drop(data);\n}\n\nverb main() {\n    erg data: Buffer = Buffer[4];\n    finish(data: dat data);\n    print(buffer_length(buffer: abs data));\n}\n";
const FACADE: &str = "open circle;\n";
const DOCUMENTED_FACADE: &str = "\"\"\"Re-export the circle operations.\"\"\"\nopen circle;\n";
const VALID_CIRCLE: &str = "open verb area() -> Int {\n    return 1;\n}\n";
const BROKEN_CIRCLE: &str = "open verb area() -> Int {\n    return missing;\n}\n";
const DOCUMENTED_MAIN: &str =
    "import shapes;\n\n\"\"\"Entry point of the overlaid test package.\"\"\"\nverb main() {\n}\n";
const DOCUMENTED_CIRCLE: &str = "\"\"\"Return the area of the unit circle used by the test.\"\"\"\nopen verb area() -> Int {\n    return 1;\n}\n";

fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-check-stdin-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let defaults = [
        ("Actus.toml", MANIFEST),
        ("src/main.act", VALID_MAIN),
        ("src/shapes/shapes.act", FACADE),
        ("src/shapes/circle.act", VALID_CIRCLE),
    ];
    for (path, content) in
        defaults.iter().filter(|default| !files.iter().any(|f| f.0 == default.0)).chain(files)
    {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

/// Runs `actus check <arguments>` with `stdin` as standard input.
fn check(root: &Path, arguments: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .args(arguments)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run actus");
    child.stdin.take().expect("stdin").write_all(stdin).expect("write stdin");
    child.wait_with_output().expect("wait for actus")
}

/// Runs the check with `--format json` and returns the status and document.
fn document(root: &Path, arguments: &[&str], stdin: &str) -> (i32, Value) {
    let mut all = vec!["--format", "json"];
    all.extend_from_slice(arguments);
    let output = check(root, &all, stdin.as_bytes());
    assert_eq!(String::from_utf8_lossy(&output.stderr), "", "standard error must stay empty");
    let document: Value = serde_json::from_slice(&output.stdout).expect("one JSON document");
    (output.status.code().expect("exit status"), document)
}

fn start(entry: &Value) -> (u64, u64) {
    let start = &entry["start"];
    (start["line"].as_u64().expect("line"), start["column"].as_u64().expect("column"))
}

/// Every file under `root` with its bytes, in lexical order.
fn snapshot(root: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let mut entries = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).expect("read directory").flatten() {
            let path = entry.path();
            if path.is_dir() {
                entries.push((path.clone(), None));
                pending.push(path);
            } else {
                let bytes = fs::read(&path).expect("read file");
                entries.push((path, Some(bytes)));
            }
        }
    }
    entries.sort();
    entries
}

#[test]
fn an_overlay_error_is_reported_at_the_overlay_position_and_the_disk_is_untouched() {
    let root = project("error", &[]);
    let overlay = format!("# first\n# second\n{MOVED_BUFFER}");
    // A check writes `Actus.lock` when it is missing, with or without an
    // overlay; run it once so the listing below shows only the overlay run.
    assert_eq!(check(&root, &[], b"").status.code(), Some(0));
    let before = snapshot(&root);
    let (status, document) = document(&root, &["--stdin-path", "src/main.act"], &overlay);
    assert_eq!(status, 1);
    let entries = document["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(entries.len(), 1, "{document}");
    assert_eq!(entries[0]["code"], "E1005");
    assert_eq!(path_in(&entries[0]["source_path"]), Path::new("src/main.act"));
    assert_eq!(start(&entries[0]), (10, 37), "two lines below the position in the plain text");
    assert_eq!(fs::read_to_string(root.join("src/main.act")).expect("read"), VALID_MAIN);
    assert_eq!(snapshot(&root), before);
}

#[test]
fn an_overlay_can_fix_a_file_that_is_broken_on_disk() {
    let root = project("fix", &[("src/main.act", BROKEN_MAIN)]);
    let broken = check(&root, &["src/main.act"], b"");
    assert_eq!(broken.status.code(), Some(1), "the disk file is broken without the overlay");
    let fixed = check(&root, &["--stdin-path", "src/main.act"], VALID_MAIN.as_bytes());
    assert_eq!(fixed.status.code(), Some(0), "{}", String::from_utf8_lossy(&fixed.stderr));
    assert_eq!(fs::read_to_string(root.join("src/main.act")).expect("read"), BROKEN_MAIN);
}

#[test]
fn an_overlay_of_a_module_file_changes_the_result_of_checking_the_entry() {
    let root = project("module", &[]);
    let clean = check(&root, &["src/main.act"], b"");
    assert_eq!(clean.status.code(), Some(0), "the baseline passes");
    let (status, document) =
        document(&root, &["src/main.act", "--stdin-path", "src/shapes/circle.act"], BROKEN_CIRCLE);
    assert_eq!(status, 1);
    let entry = &document["diagnostics"][0];
    assert_eq!(path_in(&entry["source_path"]), Path::new("src/shapes/circle.act"), "{document}");
    assert_eq!(start(entry), (2, 12));
    let broken_root = project("module-fixed", &[("src/shapes/circle.act", BROKEN_CIRCLE)]);
    let fixed = check(
        &broken_root,
        &["src/main.act", "--stdin-path", "src/shapes/circle.act"],
        VALID_CIRCLE.as_bytes(),
    );
    assert_eq!(fixed.status.code(), Some(0), "{}", String::from_utf8_lossy(&fixed.stderr));
}

#[test]
fn a_module_file_without_an_entry_is_checked_as_an_explicit_module_file() {
    let root = project("module-alone", &[]);
    let (status, document) =
        document(&root, &["--stdin-path", "src/shapes/circle.act"], BROKEN_CIRCLE);
    assert_eq!(status, 1);
    assert_eq!(
        path_in(&document["diagnostics"][0]["source_path"]),
        Path::new("src/shapes/circle.act")
    );
    assert_eq!(start(&document["diagnostics"][0]), (2, 12));
    assert_eq!(fs::read_to_string(root.join("src/shapes/circle.act")).expect("read"), VALID_CIRCLE);
}

#[test]
fn a_new_sibling_that_exists_only_as_an_overlay_resolves_through_its_facade() {
    let root = project("new-sibling", &[("src/shapes/shapes.act", "open circle;\nopen square;\n")]);
    let square = "open verb side() -> Int {\n    return 2;\n}\n";
    let without = check(&root, &["src/main.act"], b"");
    assert_eq!(without.status.code(), Some(1), "the facade opens a file that is not there");
    assert!(String::from_utf8_lossy(&without.stderr).contains("E1104"));
    let before = snapshot(&root);
    for arguments in [
        vec!["src/main.act", "--stdin-path", "src/shapes/square.act"],
        vec!["--stdin-path", "src/shapes/square.act"],
    ] {
        let output = check(&root, &arguments, square.as_bytes());
        assert_eq!(
            output.status.code(),
            Some(0),
            "{arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert_eq!(snapshot(&root), before, "no file was created");
    assert!(!root.join("src/shapes/square.act").exists());
}

#[test]
fn a_new_sibling_overlay_with_an_error_is_reported_on_its_path() {
    let root =
        project("new-sibling-error", &[("src/shapes/shapes.act", "open circle;\nopen square;\n")]);
    let broken = "open verb side() -> Int {\n    return missing;\n}\n";
    let (status, document) =
        document(&root, &["src/main.act", "--stdin-path", "src/shapes/square.act"], broken);
    assert_eq!(status, 1);
    assert_eq!(
        path_in(&document["diagnostics"][0]["source_path"]),
        Path::new("src/shapes/square.act"),
        "{document}"
    );
}

#[test]
fn strict_reports_an_undocumented_verb_that_exists_only_in_the_overlay() {
    let root = project(
        "strict-overlay",
        &[
            ("src/main.act", DOCUMENTED_MAIN),
            ("src/shapes/shapes.act", DOCUMENTED_FACADE),
            ("src/shapes/circle.act", DOCUMENTED_CIRCLE),
        ],
    );
    let baseline = check(&root, &["--strict"], b"");
    assert_eq!(baseline.status.code(), Some(0), "{}", String::from_utf8_lossy(&baseline.stderr));
    let (status, document) =
        document(&root, &["--strict", "--stdin-path", "src/shapes/circle.act"], VALID_CIRCLE);
    assert_eq!(status, 1);
    let entries = document["diagnostics"].as_array().expect("diagnostics");
    assert!(
        entries.iter().any(|entry| entry["code"] == "E1840"
            && path_in(&entry["source_path"]) == Path::new("src/shapes/circle.act")),
        "{document}"
    );
}

#[test]
fn strict_passes_a_documented_overlay_over_an_undocumented_disk_file() {
    let root = project(
        "strict-fixed",
        &[
            ("src/main.act", DOCUMENTED_MAIN),
            ("src/shapes/shapes.act", DOCUMENTED_FACADE),
            ("src/shapes/circle.act", VALID_CIRCLE),
        ],
    );
    let undocumented = check(&root, &["--strict"], b"");
    assert_eq!(undocumented.status.code(), Some(1), "the disk file is undocumented");
    let before = snapshot(&root);
    let output = check(
        &root,
        &["--strict", "--stdin-path", "src/shapes/circle.act"],
        DOCUMENTED_CIRCLE.as_bytes(),
    );
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(snapshot(&root), before);
}

#[test]
fn strict_sees_a_new_file_that_exists_only_as_an_overlay() {
    let root = project(
        "strict-new",
        &[
            ("src/main.act", DOCUMENTED_MAIN),
            ("src/shapes/shapes.act", DOCUMENTED_FACADE),
            ("src/shapes/circle.act", DOCUMENTED_CIRCLE),
        ],
    );
    let (status, document) = document(
        &root,
        &["--strict", "--stdin-path", "src/orphan.act"],
        "open verb orphan() -> Int {\n    return 1;\n}\n",
    );
    assert_eq!(status, 1);
    assert!(
        document["diagnostics"]
            .as_array()
            .expect("diagnostics")
            .iter()
            .any(|entry| entry["code"] == "E1840"
                && path_in(&entry["source_path"]) == Path::new("src/orphan.act")),
        "{document}"
    );
}

#[test]
fn standard_input_that_is_not_utf8_is_a_read_failure_of_the_path() {
    let root = project("invalid-utf8", &[]);
    let (status, document) = {
        let output =
            check(&root, &["--format", "json", "--stdin-path", "src/main.act"], b"\xff\xfe nope");
        (
            output.status.code().expect("status"),
            serde_json::from_slice::<Value>(&output.stdout).expect("one JSON document"),
        )
    };
    assert_eq!(status, 1);
    let entry = &document["diagnostics"][0];
    assert_eq!(entry["code"], "E1105");
    assert_eq!(path_in(&entry["source_path"]), Path::new("src/main.act"));
    assert!(entry["message"].as_str().expect("message").starts_with("cannot read `src/main.act`"));
    let human = check(&root, &["--stdin-path", "src/main.act"], b"\xff\xfe nope");
    assert_eq!(human.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&human.stderr).starts_with("src/main.act: error[E1105]"));
}

#[test]
fn a_missing_or_repeated_stdin_path_is_a_usage_error() {
    let root = project("usage", &[]);
    for (arguments, message) in [
        (vec!["--stdin-path"], "error: missing value after `--stdin-path`"),
        (
            vec!["--stdin-path", "src/main.act", "--stdin-path", "src/main.act"],
            "error: duplicate `--stdin-path` option",
        ),
    ] {
        let output = check(&root, &arguments, b"");
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr).trim_end(), message);
    }
}

#[test]
fn json_output_with_an_overlay_is_one_document_naming_the_path() {
    let root = project("json", &[]);
    let (status, document) = document(&root, &["--stdin-path", "src/main.act"], BROKEN_MAIN);
    assert_eq!(status, 1);
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["command"], "check");
    assert_eq!(path_in(&document["diagnostics"][0]["source_path"]), Path::new("src/main.act"));
    assert!(path_in(&document["input"]).ends_with("src/main.act"));
}
