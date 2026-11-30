//! Tests of the reports, the arguments and the repository reader.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::fixtures::{ADR_PATH, COVERING_TEST, RUST_PATH, analysis, clean_analysis};
use crate::report::{human, json, wants_json};
use crate::repository::{is_checker_file, read_inputs};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn arguments(list: &[&str]) -> Vec<String> {
    list.iter().map(|argument| (*argument).to_owned()).collect()
}

#[test]
fn format_json_with_a_space_selects_json() {
    assert!(wants_json(&arguments(&["--format", "json"])));
}

#[test]
fn format_json_with_an_equals_sign_selects_json() {
    assert!(wants_json(&arguments(&["--format=json"])));
}

#[test]
fn format_json_is_found_after_other_arguments() {
    assert!(wants_json(&arguments(&["--test-threads=4", "--nocapture", "--format", "json"])));
}

#[test]
fn unknown_arguments_do_not_select_json() {
    assert!(!wants_json(&arguments(&["--test-threads=4", "filter", "--nocapture"])));
    assert!(!wants_json(&arguments(&["--format", "text"])));
    assert!(!wants_json(&arguments(&[])));
}

#[test]
fn json_report_has_the_documented_shape() {
    let value: serde_json::Value =
        serde_json::from_str(&json(&clean_analysis())).expect("report is JSON");
    assert_eq!(value["schema_version"], 1);
    let entry = &value["requirements"]["REQ-OWN-0001"];
    assert_eq!(entry["adr"], ADR_PATH);
    assert_eq!(entry["line"], 3);
    assert!(entry["retired_by"].is_null());
    assert_eq!(entry["untested"], false);
    assert_eq!(entry["tests"][0]["path"], RUST_PATH);
    assert_eq!(entry["tests"][0]["name"], "covers_the_rule");
    assert_eq!(entry["tests"][0]["line"], 3);
    assert_eq!(entry["tests"][0]["skipped"], false);
    assert!(entry["code"].as_array().is_some_and(Vec::is_empty));
    assert!(value["adrs_without_requirements"].as_array().is_some_and(Vec::is_empty));
    assert!(value["violations"].as_array().is_some_and(Vec::is_empty));
}

#[test]
fn json_report_sorts_requirements_tests_and_code() {
    let adr = "[REQ-OWN-0001] One.\n\n[REQ-CG-0001] Two.\n";
    let rust = "/// REQ-OWN-0001, REQ-CG-0001\n#[test]\nfn zeta() {}\n/// REQ-OWN-0001\n#[test]\nfn alpha() {}\n\
                /// Code for REQ-OWN-0001.\nfn z() {}\n";
    let text = json(&analysis(adr, rust, "", Some("No entries.\n"), "0.2.1"));
    let value: serde_json::Value = serde_json::from_str(&text).expect("report is JSON");
    let keys: Vec<_> = value["requirements"].as_object().expect("object").keys().cloned().collect();
    assert_eq!(keys, ["REQ-CG-0001", "REQ-OWN-0001"]);
    let names: Vec<_> = value["requirements"]["REQ-OWN-0001"]["tests"]
        .as_array()
        .expect("array")
        .iter()
        .map(|test| test["name"].as_str().expect("name").to_owned())
        .collect();
    assert_eq!(names, ["zeta", "alpha"]);
    assert_eq!(value["requirements"]["REQ-OWN-0001"]["code"][0]["line"], 7);
}

#[test]
fn json_report_sorts_citations_from_different_files_by_path() {
    let mut inputs =
        crate::fixtures::inputs(crate::fixtures::ONE_RULE, "", "", Some("No entries.\n"), "0.2.1");
    let source = |path: &str, text: &str| crate::records::SourceText {
        path: path.to_owned(),
        text: text.to_owned(),
    };
    inputs.rust_files = vec![
        source(
            "tests/b.rs",
            "/// REQ-OWN-0001\n#[test]\nfn b() {}\n/// Code for REQ-OWN-0001.\nfn x() {}\n",
        ),
        source(
            "tests/a.rs",
            "/// REQ-OWN-0001\n#[test]\nfn a() {}\n/// Code for REQ-OWN-0001.\nfn y() {}\n",
        ),
    ];
    let value: serde_json::Value =
        serde_json::from_str(&json(&crate::checks::analyze(&inputs))).expect("JSON");
    let entry = &value["requirements"]["REQ-OWN-0001"];
    assert_eq!(entry["tests"][0]["path"], "tests/a.rs");
    assert_eq!(entry["tests"][1]["path"], "tests/b.rs");
    assert_eq!(entry["code"][0]["path"], "tests/a.rs");
    assert_eq!(entry["code"][1]["path"], "tests/b.rs");
}

#[test]
fn json_report_lists_violations_and_adrs_without_requirements() {
    let result = analysis("# Plain\n", COVERING_TEST, "", Some("No entries.\n"), "0.2.1");
    let value: serde_json::Value = serde_json::from_str(&json(&result)).expect("report is JSON");
    assert_eq!(value["adrs_without_requirements"][0], ADR_PATH);
    assert_eq!(value["violations"][0]["path"], RUST_PATH);
    assert_eq!(value["violations"][0]["line"], 3);
}

#[test]
fn human_report_counts_and_lists_problems() {
    let report = human(&clean_analysis());
    assert!(report.contains("ADRs with identifiers: 1, without: 0"));
    assert!(report.contains("identifiers defined: 1, retired: 0, covered by a test: 1"));
    assert!(report.contains("on the list without a test: 0, without a code citation: 1"));
    assert!(report.contains("problems: 0"));
    let broken = human(&analysis("[REQ-OWN-0001] A.\n", "", "", Some("No entries.\n"), "0.2.1"));
    assert!(broken.contains("problems: 1"));
    assert!(
        broken
            .contains("docs/decisions/ADR-0900-fixture.md:1: `REQ-OWN-0001` has no test that runs")
    );
}

#[test]
fn checker_files_are_recognised() {
    assert!(is_checker_file("tests/traceability.rs"));
    assert!(is_checker_file("tests/traceability_rules.rs"));
    assert!(is_checker_file("tests/traceability/checks.rs"));
    assert!(!is_checker_file("tests/traceability_other.rs"));
    assert!(!is_checker_file("tests/lexer.rs"));
}

#[test]
fn repository_reader_is_sorted_relative_and_skips_checker_files() {
    let root: PathBuf =
        std::env::temp_dir().join(format!("actus-traceability-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    for (path, text) in [
        ("docs/decisions/extension/ADR-0002-b.md", "# b\n"),
        ("docs/decisions/ADR-0001-a.md", "# a\n"),
        ("docs/decisions/notes.md", "[REQ-OWN-0001] not an ADR\n"),
        ("src/zeta.rs", "//! z\n"),
        ("src/alpha/mod.rs", "//! a\n"),
        ("tests/lexer.rs", "//! l\n"),
        ("tests/traceability.rs", "// REQ-OWN-0001\n"),
        ("tests/traceability/checks.rs", "// REQ-OWN-0001\n"),
        ("library/std/src/io/io.act", "open x;\n"),
        ("library/std/tests/a.act", "open y;\n"),
    ] {
        let file = root.join(path);
        fs::create_dir_all(file.parent().expect("parent")).expect("create directory");
        fs::write(file, text).expect("write fixture");
    }
    let inputs = read_inputs(&root, "0.2.1").expect("read fixture repository");
    let paths = |files: &[crate::records::SourceText]| {
        files.iter().map(|f| f.path.clone()).collect::<Vec<_>>()
    };
    assert_eq!(
        paths(&inputs.adrs),
        ["docs/decisions/ADR-0001-a.md", "docs/decisions/extension/ADR-0002-b.md"]
    );
    assert_eq!(paths(&inputs.rust_files), ["src/alpha/mod.rs", "src/zeta.rs", "tests/lexer.rs"]);
    assert_eq!(
        paths(&inputs.actus_files),
        ["library/std/src/io/io.act", "library/std/tests/a.act"]
    );
    assert!(inputs.untested_list.is_none());
    fs::remove_dir_all(&root).expect("remove fixture repository");
}
