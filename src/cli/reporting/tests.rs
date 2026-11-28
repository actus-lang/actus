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
fn a_message_finding_prints_as_an_error_line() {
    let finding = Finding::message("cannot read `x.act`: gone");
    assert_eq!(finding.render(true), "error: cannot read `x.act`: gone");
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
    let mut sink: Vec<Finding> = Vec::new();
    sink.report(Finding::message("first"));
    sink.report_all(vec![Finding::message("second"), Finding::message("third")]);
    assert_eq!(
        sink,
        vec![Finding::message("first"), Finding::message("second"), Finding::message("third")]
    );
}
