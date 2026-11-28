use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use actus::diagnostics::{DiagnosticCode, catalog_entries};

fn actus(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus")).args(arguments).output().expect("run actus")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn catalog_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/language/diagnostics")
}

fn catalog_files() -> Vec<(String, PathBuf)> {
    let mut files: Vec<(String, PathBuf)> = fs::read_dir(catalog_directory())
        .expect("list the catalog")
        .filter_map(|entry| {
            let path = entry.expect("catalog entry").path();
            let code = path.file_name()?.to_str()?.strip_suffix(".md")?.to_owned();
            code.starts_with('E').then_some((code, path))
        })
        .collect();
    files.sort();
    files
}

fn assert_rejected(arguments: &[&str], expected_in_stderr: &str) {
    let output = actus(arguments);
    assert_eq!(output.status.code(), Some(2), "{arguments:?}: {}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{arguments:?} wrote to stdout: {}", stdout(&output));
    let message = stderr(&output);
    assert!(message.starts_with("error: "), "{arguments:?}: {message}");
    assert!(message.contains(expected_in_stderr), "{arguments:?}: {message}");
}

#[test]
fn explain_prints_the_title_the_text_and_indented_examples() {
    let output = actus(&["explain", "E1005"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stderr(&output).is_empty());
    let text = stdout(&output);
    assert_eq!(text.lines().next(), Some("E1005: use of a moved binding"));
    assert!(text.contains("A `dat` argument, an assignment to another owner"));
    assert!(text.contains("\n    verb finish(dat data: Buffer) {\n        drop(data);\n    }\n"));
    assert!(text.ends_with("}\n") && !text.ends_with("\n\n"));
}

#[test]
fn explain_prints_no_markdown_markers() {
    for (code, _) in catalog_files() {
        let text = stdout(&actus(&["explain", &code]));
        for line in text.lines() {
            assert!(!line.starts_with('#'), "{code}: heading marker in `{line}`");
            assert!(!line.contains("```"), "{code}: fence marker in `{line}`");
        }
    }
}

#[test]
fn every_catalog_file_explains_with_exit_zero() {
    let files = catalog_files();
    assert!(files.len() > 100, "the catalog directory is read, found {}", files.len());
    for (code, _) in files {
        let output = actus(&["explain", &code]);
        assert_eq!(output.status.code(), Some(0), "{code}: {}", stderr(&output));
        assert!(stdout(&output).starts_with(&format!("{code}: ")), "{code}");
    }
}

#[test]
fn the_embedded_catalog_has_one_entry_per_catalog_file() {
    let files: Vec<String> = catalog_files().into_iter().map(|(code, _)| code).collect();
    let embedded: Vec<&str> = catalog_entries().map(|entry| entry.code()).collect();
    assert_eq!(embedded, files);
}

#[test]
fn a_malformed_code_is_rejected_naming_the_argument() {
    assert_rejected(&["explain", "e1005"], "`e1005` is not a diagnostic code");
    assert_rejected(&["explain", "E12"], "`E12` is not a diagnostic code");
    assert_rejected(&["explain", "X1005"], "`X1005` is not a diagnostic code");
    assert_rejected(&["explain", "E10050"], "`E10050` is not a diagnostic code");
}

#[test]
fn a_code_without_an_entry_is_rejected_naming_the_code() {
    assert_rejected(&["explain", "E9999"], "no entry for `E9999`");
}

#[test]
fn a_retired_code_is_rejected_as_retired() {
    let retired = DiagnosticCode::RETIRED.first().expect("the registry retires a code");
    assert_rejected(
        &["explain", retired.as_str()],
        &format!("`{}` is a retired code", retired.as_str()),
    );
}

#[test]
fn a_missing_code_is_a_usage_error() {
    assert_rejected(&["explain"], "missing diagnostic code");
    assert_rejected(&["explain", "--format", "json"], "missing diagnostic code");
}

#[test]
fn a_second_code_is_rejected_naming_it() {
    assert_rejected(
        &["explain", "E1005", "E1006"],
        "unexpected argument `E1006` for `actus explain`",
    );
}

#[test]
fn an_unknown_option_is_rejected_naming_option_and_command() {
    assert_rejected(&["explain", "--bogus"], "unknown option `--bogus` for `actus explain`");
    assert_rejected(&["explain", "E1005", "-z"], "unknown option `-z` for `actus explain`");
}

#[test]
fn json_format_is_one_document_with_the_entry_unchanged() {
    let output = actus(&["explain", "E1005", "--format", "json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stderr(&output).is_empty());
    let document: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("JSON");
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["command"], "explain");
    assert_eq!(document["code"], "E1005");
    assert_eq!(document["title"], "use of a moved binding");
    let file = fs::read_to_string(catalog_directory().join("E1005.md")).expect("read E1005.md");
    assert_eq!(document["markdown"], file.as_str());
    assert_eq!(document.as_object().expect("object").len(), 5);
}

#[test]
fn format_human_equals_the_default_output() {
    let default = actus(&["explain", "E1140"]);
    let human = actus(&["explain", "--format", "human", "E1140"]);
    assert_eq!(stdout(&human), stdout(&default));
}

#[test]
fn an_unsupported_format_is_rejected_listing_the_names() {
    assert_rejected(&["explain", "E1005", "--format", "sarif"], "`sarif`");
    assert_rejected(&["explain", "E1005", "--format"], "missing value after `--format`");
    assert_rejected(&["explain", "E1005", "--format", "json", "--format", "json"], "duplicate");
}

#[test]
fn json_format_keeps_errors_as_plain_stderr() {
    assert_rejected(&["explain", "E9999", "--format", "json"], "no entry for `E9999`");
}

#[test]
fn help_names_the_command() {
    let command_help = actus(&["explain", "--help"]);
    assert_eq!(command_help.status.code(), Some(0));
    assert!(stdout(&command_help).starts_with("usage: actus explain <E####>"));
    assert!(stdout(&actus(&["--help"])).contains("  explain  "));
}
