use std::path::Path;

use crate::configuration::CompilerConfiguration;
use crate::diagnostics::{Diagnostic, STRICT_DOCUMENTATION_MISSING};
use crate::lexer::SourceSpan;

use super::{ColorPolicy, Finding, FindingSink};

fn diagnostic_at(offset: usize) -> Diagnostic {
    Diagnostic::error(STRICT_DOCUMENTATION_MISSING, SourceSpan::new(offset, offset), "no docs")
}

#[test]
fn a_located_finding_prints_its_path_line_and_column() {
    let finding = Finding::located(
        Path::new("src/main.act"),
        "one\ntwo\n",
        diagnostic_at(5),
        ColorPolicy::WhenTerminal,
    );
    assert_eq!(finding.render(false), "src/main.act: error[E1840] at 2:2: no docs");
}

#[test]
fn a_located_finding_is_colored_only_on_a_terminal_and_only_when_allowed() {
    let source = "one\n";
    let colored =
        Finding::located(Path::new("a.act"), source, diagnostic_at(0), ColorPolicy::WhenTerminal);
    assert!(colored.render(true).contains("\x1b["));
    assert!(!colored.render(false).contains("\x1b["));
    let plain = Finding::located(Path::new("a.act"), source, diagnostic_at(0), ColorPolicy::Never);
    assert!(!plain.render(true).contains("\x1b["));
}

#[test]
fn an_unlocated_finding_with_a_path_prints_the_path_and_no_position() {
    let finding = Finding::unlocated(Some("lib/api.act"), diagnostic_at(0));
    assert_eq!(finding.render(false), "lib/api.act: error[E1840]: no docs");
}

#[test]
fn an_unlocated_finding_without_a_path_prints_no_path() {
    let finding = Finding::unlocated(None, diagnostic_at(0));
    assert_eq!(finding.render(false), "error[E1840]: no docs");
}

#[test]
fn a_configuration_finding_renders_exactly_as_the_error_report() {
    let directory = std::env::temp_dir().join(format!("actus-reporting-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("create the manifest directory");
    std::fs::write(directory.join("Actus.toml"), "[package]\nname = \"1app\"\n")
        .expect("write the manifest");
    let error = CompilerConfiguration::from_input_path(&directory)
        .expect_err("a package name that starts with a digit is rejected");
    let strict = CompilerConfiguration::from_input_path_strict(&directory)
        .expect_err("the same failure in strict mode");
    let finding = Finding::from_configuration(&error.finding());
    assert_eq!(finding.render(true), error.report());
    assert_eq!(Finding::from_configuration(strict.finding()).render(true), strict.to_string());
    assert!(matches!(finding, Finding::Located { .. }), "{finding:?}");
    assert!(error.report().contains(" at 1:1: "), "{}", error.report());
    std::fs::remove_dir_all(&directory).expect("remove the manifest directory");
}

#[test]
fn a_vector_sink_collects_findings_in_order_without_printing() {
    let finding = |offset| Finding::unlocated(None, diagnostic_at(offset));
    let mut sink: Vec<Finding> = Vec::new();
    sink.report(finding(1));
    sink.report_all(vec![finding(2), finding(3)]);
    assert_eq!(sink, vec![finding(1), finding(2), finding(3)]);
}

#[test]
fn the_json_sink_builds_the_check_document_in_report_order() {
    let mut sink = super::JsonSink::default();
    sink.report(Finding::unlocated(Some("lib/api.act"), diagnostic_at(0)));
    sink.report(Finding::located(
        Path::new("src/main.act"),
        "one\n\u{e9}\u{e9}x\n",
        diagnostic_at(8),
        ColorPolicy::WhenTerminal,
    ));
    sink.report_success("checked".to_owned());
    let document = sink.check_document("src/main.act", true, false);
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["command"], "check");
    assert_eq!(document["input"], "src/main.act");
    assert_eq!(document["strict"], true);
    assert_eq!(document["success"], false);
    let entries = document["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["source_path"], "lib/api.act");
    assert_eq!(entries[0]["span"], serde_json::Value::Null);
    assert_eq!(entries[1]["source_path"], "src/main.act");
    assert_eq!(entries[1]["start"], serde_json::json!({ "line": 2, "column": 3 }));
}
