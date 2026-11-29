use std::fs;
use std::path::{Path, PathBuf};

use crate::diagnostics::{Diagnostic, STRICT_DOCUMENTATION_MISSING};
use crate::lexer::SourceSpan;

use super::{
    BindingLookupError, CheckOutcome, CheckRequest, ConformanceMode, FactsRequest, Finding,
    FindingOrigin, ProjectFacts, SourceOverlay, run_project_check, run_project_facts,
};
use crate::ast::Role;
use crate::semantic::OwnershipState;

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

const PACKAGE_MAIN: &str = "import { open util };\nverb main() -> Int {\n    erg total: u32 = double(value: 3u32);\n    return 0;\n}\n";
const PACKAGE_UTIL_FACADE: &str = "open helper;\n";
const PACKAGE_HELPER: &str = "open verb double(erg value: u32) -> u32 {\n    erg result: u32 = value * 2u32;\n    return result;\n}\n";

/// A package of an entry file and the module `util`, which has a facade and
/// one sibling file.
fn package(name: &str, main: &str) -> PathBuf {
    let root = project(name, main);
    fs::create_dir_all(root.join("src/util")).expect("create the module directory");
    fs::write(root.join("src/util/util.act"), PACKAGE_UTIL_FACADE).expect("write the facade");
    fs::write(root.join("src/util/helper.act"), PACKAGE_HELPER).expect("write the sibling");
    root
}

fn facts_of(entry: &Path, overlays: Vec<SourceOverlay>) -> ProjectFacts {
    let request = FactsRequest { input: Some(entry.display().to_string()), overlays };
    run_project_facts(&request).unwrap_or_else(|outcome| panic!("{:?}", outcome.findings))
}

fn binding_names(facts: &ProjectFacts, path: &Path) -> Vec<String> {
    let file = facts.file(path).expect("facts of the file");
    file.facts.bindings.iter().map(|binding| binding.name.clone()).collect()
}

#[test]
fn a_package_has_file_local_facts_for_every_file() {
    let root = package("facts-package", PACKAGE_MAIN);
    let entry = root.join("src/main.act");
    let helper = root.join("src/util/helper.act");
    let facts = facts_of(&entry, Vec::new());
    assert_eq!(
        facts.files.len(),
        2,
        "{:?}",
        facts.files.iter().map(|f| &f.path).collect::<Vec<_>>()
    );
    let main_file = facts.file(&entry).expect("entry facts");
    let total = main_file.facts.bindings.iter().find(|b| b.name == "total").expect("total");
    assert!(main_file.source[total.span.start..total.span.end].starts_with("erg total"));
    let helper_file = facts.file(&helper).expect("helper facts");
    let result = helper_file.facts.bindings.iter().find(|b| b.name == "result").expect("result");
    assert!(helper_file.source[result.span.start..result.span.end].starts_with("erg result"));
    assert_eq!(binding_names(&facts, &entry), ["total"]);
    assert!(binding_names(&facts, &helper).contains(&"value".to_owned()));
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn an_overlay_changes_the_facts_and_the_disk_is_untouched() {
    let root = package("facts-overlay", PACKAGE_MAIN);
    let entry = root.join("src/main.act");
    let renamed = PACKAGE_MAIN.replace("total", "amount");
    let facts = facts_of(&entry, vec![overlay(&entry, &renamed)]);
    assert_eq!(binding_names(&facts, &entry), ["amount"]);
    assert_eq!(fs::read_to_string(&entry).expect("entry"), PACKAGE_MAIN, "disk is not written");
    fs::remove_dir_all(&root).expect("remove the project");
}

const MOVE_MAIN: &str = "verb take(dat bytes: Buffer) {\n}\nverb main() -> Int {\n    erg data = Buffer[2];\n    take(bytes: data);\n    erg later: u32 = 1u32;\n    return 0;\n}\n";

fn names(bindings: &[super::BindingReport]) -> Vec<&str> {
    bindings.iter().map(|binding| binding.name.as_str()).collect()
}

#[test]
fn a_line_lookup_reports_the_bindings_declared_by_then_with_their_scope_end_state() {
    let root = project("lookup-line", MOVE_MAIN);
    let entry = root.join("src/main.act");
    let facts = facts_of(&entry, Vec::new());
    let at_declaration = facts.bindings_at(&entry, 4, None).expect("line 4");
    assert_eq!(names(&at_declaration), ["data"]);
    let data = &at_declaration[0];
    assert_eq!((data.role.clone(), data.type_name.as_str()), (Role::Erg, "Buffer"));
    assert_eq!((data.line, data.column), (4, 5));
    // The analyzer records no state per statement: `data` is moved by the
    // call on line 5 and is reported as moved on line 4 as well.
    assert_eq!(data.ownership, OwnershipState::Moved);
    let at_return = facts.bindings_at(&entry, 7, None).expect("line 7");
    assert_eq!(names(&at_return), ["data", "later"]);
    let in_take = facts.bindings_at(&entry, 1, None).expect("line 1");
    assert_eq!(names(&in_take), ["bytes"]);
    assert_eq!(in_take[0].role, Role::Dat);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn a_column_lookup_leaves_out_what_is_declared_later_on_the_line() {
    let root = project("lookup-column", MOVE_MAIN);
    let entry = root.join("src/main.act");
    let facts = facts_of(&entry, Vec::new());
    assert_eq!(names(&facts.bindings_at(&entry, 6, Some(1)).expect("column 1")), ["data"]);
    assert_eq!(names(&facts.bindings_at(&entry, 6, Some(5)).expect("column 5")), ["data", "later"]);
    let relative_to_root = root.join("src/../src/main.act");
    assert_eq!(names(&facts.bindings_at(&relative_to_root, 7, None).expect("same file")).len(), 2);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn a_lookup_outside_the_file_is_an_error() {
    let root = project("lookup-range", MOVE_MAIN);
    let entry = root.join("src/main.act");
    let facts = facts_of(&entry, Vec::new());
    assert_eq!(facts.bindings_at(&entry, 0, None), Err(BindingLookupError::OutOfRange));
    assert_eq!(facts.bindings_at(&entry, 99, None), Err(BindingLookupError::OutOfRange));
    assert_eq!(facts.bindings_at(&entry, 4, Some(0)), Err(BindingLookupError::OutOfRange));
    assert_eq!(facts.bindings_at(&entry, 4, Some(99)), Err(BindingLookupError::OutOfRange));
    let other = root.join("src/other.act");
    assert_eq!(facts.bindings_at(&other, 1, None), Err(BindingLookupError::UnknownFile));
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn a_project_with_an_error_gives_the_findings_of_the_check_and_no_facts() {
    let root = project("facts-error", BROKEN_MAIN);
    let entry = root.join("src/main.act");
    let request = FactsRequest { input: Some(entry.display().to_string()), overlays: Vec::new() };
    let outcome = run_project_facts(&request).expect_err("a broken project has no facts");
    let checked = run_project_check(&request_for(&entry));
    assert_eq!(outcome.status, 1);
    assert_eq!(outcome.findings, checked.findings);
    assert_eq!(outcome.input, checked.input);
    fs::remove_dir_all(&root).expect("remove the project");
}

fn request_for(entry: &Path) -> CheckRequest {
    CheckRequest {
        input: Some(entry.display().to_string()),
        mode: ConformanceMode::Standard,
        overlays: Vec::new(),
    }
}
