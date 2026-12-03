//! String literal escapes (ADR-0137, bug #169) as the CLI and the analyzer show them: the E0028
//! diagnostic, its explanation, and a `meta` string that is shown decoded.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;
use serde_json::Value;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

const MANIFEST: &str =
    "[package]\nname = \"escapes\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

fn check_json(source: &str) -> (Output, Value) {
    let root = std::env::temp_dir().join(format!("actus-escapes-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create fixture");
    fs::write(root.join("Actus.toml"), MANIFEST).expect("manifest");
    fs::write(root.join("src/main.act"), source).expect("source");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", "--format", "json"])
        .current_dir(&root)
        .output()
        .expect("run actus");
    let document = serde_json::from_slice(&output.stdout).expect("one JSON document");
    let _ = fs::remove_dir_all(PathBuf::from(&root));
    (output, document)
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn an_invalid_escape_is_e0028_with_the_escape_as_written_and_its_span() {
    let source = "verb main() {\n    println(string: \"one\\qtwo\");\n}\n";
    let (output, document) = check_json(source);
    assert_eq!(output.status.code(), Some(1));
    let diagnostics = document["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics.len(), 1, "{document}");
    let entry = &diagnostics[0];
    assert_eq!(entry["code"], "E0028");
    assert_eq!(entry["phase"], "lexical");
    let start = source.find("\\q").expect("the escape");
    assert_eq!(entry["span"]["start"], start);
    assert_eq!(entry["span"]["end"], start + 2);
    assert_eq!(entry["start"]["line"], 2);
    assert_eq!(entry["start"]["column"], 25);
    let message = entry["message"].as_str().expect("message");
    assert!(message.starts_with("invalid string escape `\\q`; "), "{message}");
    for valid in ["`\\n`", "`\\t`", "`\\r`", "`\\\\`", "`\\\"`", "`\\u{H...}`"] {
        assert!(message.contains(valid), "{valid} is not listed: {message}");
    }
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn a_unicode_escape_that_is_not_a_scalar_value_is_e0028() {
    let source = "verb main() {\n    println(string: \"\\u{D800}\");\n}\n";
    let (_, document) = check_json(source);
    let entry = &document["diagnostics"][0];
    assert_eq!(entry["code"], "E0028");
    let start = source.find("\\u").expect("the escape");
    assert_eq!(entry["span"]["start"], start);
    assert_eq!(entry["span"]["end"], start + "\\u{D800}".len());
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn a_program_with_only_valid_escapes_has_no_diagnostics() {
    let source =
        "verb main() {\n    println(string: \"a\\tb\\n\\\"c\\\" \\\\ \\u{41}\\u{1F600}\");\n}\n";
    let (output, document) = check_json(source);
    assert_eq!(output.status.code(), Some(0), "{document}");
    assert_eq!(document["diagnostics"].as_array().map(Vec::len), Some(0));
}

/// REQ-LEX-0008, BUG-0169
#[test]
fn a_nul_escape_is_e0028_and_says_a_string_cannot_hold_nul() {
    for escape in ["\\0", "\\u{0}"] {
        let source = format!("verb main() {{\n    println(string: \"a{escape}b\");\n}}\n");
        let (output, document) = check_json(&source);
        assert_eq!(output.status.code(), Some(1));
        let entry = &document["diagnostics"][0];
        assert_eq!(entry["code"], "E0028");
        let start = source.find(escape).expect("the escape");
        assert_eq!(entry["span"]["start"], start);
        assert_eq!(entry["span"]["end"], start + escape.len());
        let message = entry["message"].as_str().expect("message");
        assert!(message.contains("cannot hold the NUL character"), "{message}");
    }
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn explain_prints_the_page_of_e0028() {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["explain", "E0028"])
        .output()
        .expect("run actus");
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("E0028: invalid string escape"), "{text}");
    assert!(text.contains("\\u{H...}"), "{text}");
}

/// REQ-LEX-0005, BUG-0169
#[test]
fn a_must_use_reason_with_escapes_is_shown_decoded() {
    let source = "meta must_use(\"say \\\"why\\\"\\u{21}\") verb status() -> Int { return 0; } \
                  verb main() -> Int { status(); return 0; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    let error = analyze(&parse(tokens).expect("parses")).expect_err("the result is discarded");
    let message = semantic_diagnostic(&error).message().to_owned();
    assert!(message.ends_with("say \"why\"!"), "{message}");
}

/// REQ-LEX-0008, BUG-0174
#[test]
fn a_raw_nul_in_a_string_literal_is_e0028_over_the_character() {
    let source = "verb main() {\n    println(string: \"a\0b\");\n}\n";
    let (output, document) = check_json(source);
    assert_eq!(output.status.code(), Some(1));
    let diagnostics = document["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics.len(), 1, "{document}");
    let entry = &diagnostics[0];
    assert_eq!(entry["code"], "E0028");
    let start = source.find('\0').expect("the NUL");
    assert_eq!(entry["span"]["start"], start);
    assert_eq!(entry["span"]["end"], start + 1);
    let message = entry["message"].as_str().expect("message");
    assert!(message.contains("cannot hold the NUL character"), "{message}");
}
