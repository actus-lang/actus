//! `actus check --format json` (ADR-0127): one JSON document on standard
//! output, nothing on standard error, the exit status unchanged.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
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
    "[package]\nname = \"checked\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const EMPTY_MAIN: &str = "verb main() {\n}\n";
const MOVED_BUFFER: &str = "verb finish(dat data: Buffer) {\n    drop(data);\n}\n\nverb main() {\n    erg data: Buffer = Buffer[4];\n    finish(data: dat data);\n    print(buffer_length(buffer: abs data));\n}\n";

fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-check-json-{name}-{}", unique_suffix()));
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

fn run(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

fn text(stream: &[u8]) -> String {
    String::from_utf8_lossy(stream).replace('\\', "/")
}

/// Runs `actus check --format json`, asserts the contract of the stream and
/// returns the one document.
fn document(root: &Path, arguments: &[&str]) -> (i32, Value) {
    let mut all = vec!["--format", "json"];
    all.extend_from_slice(arguments);
    let output = run(root, &all);
    assert_eq!(text(&output.stderr), "", "standard error must stay empty");
    let document: Value = serde_json::from_slice(&output.stdout).expect("one JSON document");
    let status = output.status.code().expect("exit status");
    assert_eq!(document["success"], status == 0);
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["command"], "check");
    (status, document)
}

/// The `L:C` the terminal prints after `at` on its first line.
fn terminal_position(root: &Path, arguments: &[&str]) -> (u64, u64) {
    let output = run(root, arguments);
    let stderr = text(&output.stderr);
    let line = stderr.lines().next().expect("a terminal line");
    let position = line.split(" at ").nth(1).expect("a position").split(':').collect::<Vec<_>>();
    (position[0].parse().expect("line"), position[1].parse().expect("column"))
}

fn position(entry: &Value, key: &str) -> (u64, u64) {
    (entry[key]["line"].as_u64().expect("line"), entry[key]["column"].as_u64().expect("column"))
}

#[test]
fn a_passing_project_has_no_diagnostics_and_prints_no_success_line() {
    let root = project("pass", &[]);
    let output = run(&root, &["--format", "json"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "");
    let stdout = text(&output.stdout);
    assert!(!stdout.contains("successfully"), "{stdout}");
    let document: Value = serde_json::from_str(&stdout).expect("one JSON document");
    assert_eq!(document["success"], true);
    assert_eq!(document["strict"], false);
    assert_eq!(document["diagnostics"], serde_json::json!([]));
    assert!(path_in(&document["input"]).ends_with("src/main.act"), "{document}");
}

#[test]
fn a_semantic_error_has_the_code_file_span_and_the_terminal_position() {
    let root = project("semantic", &[("src/main.act", MOVED_BUFFER)]);
    let (status, document) = document(&root, &[]);
    assert_eq!(status, 1);
    let entries = document["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(entries.len(), 1, "{document}");
    let entry = &entries[0];
    assert_eq!(entry["code"], "E1005");
    assert_eq!(entry["severity"], "error");
    assert_eq!(entry["phase"], "semantic");
    assert!(path_in(&entry["source_path"]).ends_with("src/main.act"));
    assert!(entry["span"]["start"].as_u64() < entry["span"]["end"].as_u64(), "{entry}");
    assert_eq!(entry["explanation"], Value::Null);
    assert_eq!(entry["related"], serde_json::json!([]));
    let terminal = terminal_position(&root, &[]);
    assert_eq!(position(entry, "start"), terminal);
    assert_eq!(terminal, (8, 37), "the use of `data` after the move");
}

#[test]
fn a_parse_error_is_located_where_the_terminal_says() {
    let root = project("parse", &[("src/main.act", "verb main( {\n}\n")]);
    let (status, document) = document(&root, &[]);
    assert_eq!(status, 1);
    let entry = &document["diagnostics"][0];
    assert_eq!(entry["phase"], "parser");
    assert!(entry["span"].is_object(), "{entry}");
    assert_eq!(position(entry, "start"), terminal_position(&root, &[]));
}

#[test]
fn a_configuration_error_is_located_in_the_manifest() {
    let root = project("configuration", &[("Actus.toml", "[package\nname = \"app\"\n")]);
    let (status, document) = document(&root, &[]);
    assert_eq!(status, 1);
    let entry = &document["diagnostics"][0];
    assert_eq!(entry["code"], "E1800");
    assert_eq!(entry["phase"], "configuration");
    assert!(entry["source_path"].as_str().expect("path").ends_with("Actus.toml"));
    assert_eq!(position(entry, "start"), terminal_position(&root, &[]));
}

#[test]
fn a_facade_that_opens_a_missing_sibling_is_located_at_its_open_line() {
    let root = project(
        "sibling",
        &[
            ("src/main.act", "import shapes;\n\nverb main() {\n}\n"),
            ("src/shapes/shapes.act", "\nopen circle;\n"),
        ],
    );
    let (status, document) = document(&root, &[]);
    assert_eq!(status, 1);
    let entry = &document["diagnostics"][0];
    assert_eq!(entry["code"], "E1104");
    assert!(path_in(&entry["source_path"]).ends_with("src/shapes/shapes.act"));
    assert_eq!(position(entry, "start"), (2, 1));
}

#[test]
fn a_missing_module_has_a_file_but_no_span_or_position() {
    let root = project("missing", &[("src/main.act", "import shapes;\n\nverb main() {\n}\n")]);
    let (status, document) = document(&root, &[]);
    assert_eq!(status, 1);
    let entry = &document["diagnostics"][0];
    assert_eq!(entry["code"], "E1101");
    assert!(path_in(&entry["source_path"]).ends_with("src/main.act"));
    for key in ["span", "start", "end"] {
        assert_eq!(entry[key], Value::Null, "{key}");
    }
}

#[test]
fn strict_mode_reports_undocumented_verbs_and_says_it_is_strict() {
    let root = project("strict", &[]);
    let (status, document) = document(&root, &["--strict"]);
    assert_eq!(status, 1);
    assert_eq!(document["strict"], true);
    assert_eq!(document["success"], false);
    let entries = document["diagnostics"].as_array().expect("diagnostics");
    assert!(entries.iter().any(|entry| entry["code"] == "E1840"), "{document}");
}

#[test]
fn an_input_file_that_cannot_be_read_has_a_code_and_a_file() {
    let root = project("unreadable", &[]);
    fs::write(root.join("src/main.act"), b"\xff\xfe not utf-8").expect("write invalid text");
    let (status, document) = document(&root, &["src/main.act"]);
    assert_eq!(status, 1);
    let entry = &document["diagnostics"][0];
    assert_eq!(entry["code"], "E1105");
    assert_eq!(path_in(&entry["source_path"]), Path::new("src/main.act"));
    assert_eq!(entry["span"], Value::Null);
    assert!(entry["message"].as_str().expect("message").starts_with("cannot read `src/main.act`"));
    let human = run(&root, &["src/main.act"]);
    assert!(
        text(&human.stderr).starts_with("src/main.act: error[E1105]: cannot read `src/main.act`: "),
        "{}",
        text(&human.stderr)
    );
}

#[test]
fn an_error_in_an_explicit_module_file_is_located_in_that_file() {
    let root = project(
        "module-file",
        &[
            ("src/main.act", "import shapes;\n\nverb main() {\n}\n"),
            ("src/shapes/shapes.act", "open circle;\n"),
            ("src/shapes/circle.act", "open verb area() -> Int {\n    return missing;\n}\n"),
        ],
    );
    let arguments = ["src/shapes/circle.act"];
    let (status, document) = document(&root, &arguments);
    assert_eq!(status, 1);
    let entry = &document["diagnostics"][0];
    assert!(entry["source_path"].as_str().expect("path").ends_with("circle.act"), "{entry}");
    assert_eq!(position(entry, "start"), terminal_position(&root, &arguments));
}

#[test]
fn format_human_prints_what_the_default_prints() {
    for files in [vec![], vec![("src/main.act", MOVED_BUFFER)]] {
        let root = project("human", &files);
        let default = run(&root, &[]);
        let human = run(&root, &["--format", "human"]);
        assert_eq!(human.status, default.status);
        assert_eq!(human.stdout, default.stdout);
        assert_eq!(human.stderr, default.stderr);
    }
}

#[test]
fn a_usage_error_is_plain_text_on_standard_error() {
    let root = project("usage", &[]);
    for arguments in [
        vec!["--format", "sarif"],
        vec!["--format"],
        vec!["--format", "json", "--format", "json"],
        vec!["--format", "json", "--bogus"],
    ] {
        let output = run(&root, &arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert_eq!(output.stdout, Vec::<u8>::new(), "{arguments:?}");
        let stderr = text(&output.stderr);
        assert!(stderr.starts_with("error: "), "{arguments:?}: {stderr}");
        assert!(serde_json::from_str::<Value>(&stderr).is_err(), "{stderr}");
    }
}
