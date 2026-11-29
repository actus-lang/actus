use std::fs;
use std::path::{Path, PathBuf};

use crate::diagnostics::{Diagnostic, STRICT_DOCUMENTATION_MISSING};
use crate::lexer::SourceSpan;

use super::{
    CheckOutcome, CheckRequest, ConformanceMode, Finding, FindingOrigin, SourceOverlay,
    run_project_check,
};

const MANIFEST: &str =
    "[package]\nname = \"overlaid\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const VALID_MAIN: &str = "verb main() {\n}\n";
const BROKEN_MAIN: &str = "verb main() {\n    return missing;\n}\n";

fn diagnostic_at(offset: usize) -> Diagnostic {
    Diagnostic::error(STRICT_DOCUMENTATION_MISSING, SourceSpan::new(offset, offset), "no docs")
}

/// A project directory whose `src/main.act` holds `main`.
fn project(name: &str, main: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("actus-project-check-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create the source directory");
    fs::write(root.join("Actus.toml"), MANIFEST).expect("write the manifest");
    fs::write(root.join("src/main.act"), main).expect("write the entry file");
    root
}

fn request(entry: &Path, overlay: SourceOverlay) -> CheckRequest {
    CheckRequest {
        input: Some(entry.display().to_string()),
        mode: ConformanceMode::Standard,
        overlays: vec![overlay],
    }
}

fn overlay(path: &Path, text: &str) -> SourceOverlay {
    SourceOverlay { path: path.to_path_buf(), content: Ok(text.to_owned()) }
}

fn failure_codes(outcome: &CheckOutcome) -> Vec<String> {
    outcome.document()["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter()
        .map(|entry| entry["code"].as_str().expect("code").to_owned())
        .collect()
}

#[test]
fn an_overlay_replaces_a_broken_file_on_disk() {
    let root = project("fixes-disk", BROKEN_MAIN);
    let entry = root.join("src/main.act");
    let outcome = run_project_check(&request(&entry, overlay(&entry, VALID_MAIN)));
    assert_eq!(outcome.status, 0, "{:?}", outcome.findings);
    assert!(outcome.findings.is_empty());
    assert_eq!(outcome.input, entry.display().to_string());
    assert_eq!(fs::read_to_string(&entry).expect("entry"), BROKEN_MAIN, "disk is not written");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn an_overlay_with_an_error_fails_although_the_file_on_disk_is_valid() {
    let root = project("breaks-disk", VALID_MAIN);
    let entry = root.join("src/main.act");
    let outcome = run_project_check(&request(&entry, overlay(&entry, BROKEN_MAIN)));
    assert_eq!(outcome.status, 1);
    assert_eq!(outcome.findings.len(), 1, "{:?}", outcome.findings);
    assert!(matches!(outcome.findings[0], Finding::Located { origin: FindingOrigin::Source, .. }));
    assert_eq!(outcome.document()["success"], false);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn an_overlay_that_could_not_be_read_is_a_module_read_failure() {
    let root = project("unreadable", VALID_MAIN);
    let entry = root.join("src/main.act");
    let failed = SourceOverlay {
        path: entry.clone(),
        content: Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "not UTF-8")),
    };
    let outcome = run_project_check(&request(&entry, failed));
    assert_eq!(outcome.status, 1);
    assert_eq!(failure_codes(&outcome), ["E1105"]);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn the_document_lists_the_findings_in_report_order() {
    let outcome = CheckOutcome {
        status: 1,
        input: "src/main.act".to_owned(),
        strict: true,
        findings: vec![
            Finding::unlocated(Some("lib/api.act"), diagnostic_at(0)),
            Finding::located(
                Path::new("src/main.act"),
                "one\n\u{e9}\u{e9}x\n",
                diagnostic_at(8),
                FindingOrigin::Source,
            ),
        ],
    };
    let document = outcome.document();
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
