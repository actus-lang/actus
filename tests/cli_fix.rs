//! `actus fix` (ADR-0135): safe fixes applied in rounds, `review` fixes only
//! listed, nothing written under `--dry-run`, and no source outside the
//! project written.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

const MANIFEST: &str =
    "[package]\nname = \"fixed\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a directory, even with the same label
/// (bugs #142, #148, #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-fix-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create directory");
    fs::canonicalize(&root).expect("canonical directory")
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
    fs::write(path, text).expect("write file");
}

fn project(name: &str, main: &str) -> PathBuf {
    let root = scratch(name);
    write(&root, "Actus.toml", MANIFEST);
    write(&root, "src/main.act", main);
    root
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn read(root: &Path, relative: &str) -> String {
    fs::read_to_string(root.join(relative)).expect("read file")
}

fn check_passes(root: &Path) {
    let output = actus(root, &["check"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
}

const INS_LOCAL: &str = "verb main() -> Int {\n    ins value: Int = 0;\n    return value;\n}\n";
const TWO_VERBS: &str = "verb first() -> Int {\n    ins a: Int = 1;\n    return a;\n}\n\nverb second() -> Int {\n    ins b: Int = 2;\n    return b;\n}\n\nverb main() -> Int {\n    return first() + second();\n}\n";
const TWO_VERBS_FIXED: &str = "verb first() -> Int {\n    erg a: Int = 1;\n    return a;\n}\n\nverb second() -> Int {\n    erg b: Int = 2;\n    return b;\n}\n\nverb main() -> Int {\n    return first() + second();\n}\n";
const SAFE_THEN_REVIEW: &str = "verb bump(ins value: Int) {\n    value += 1;\n}\n\nverb first() -> Int {\n    ins a: Int = 1;\n    return a;\n}\n\nverb main() {\n    erg a: Int = 2;\n    bump(value: abs a);\n}\n";
const DEPENDENT_CALL: &str = "verb bump(ins value: Int) {\n    value += 1;\n}\n\nverb main() -> Int {\n    ins n: Int = 0;\n    bump(value: n);\n    return n;\n}\n";
const DEPENDENT_CALL_FIXED: &str = "verb bump(ins value: Int) {\n    value += 1;\n}\n\nverb main() -> Int {\n    erg n: Int = 0;\n    bump(value: ins n);\n    return n;\n}\n";

/// REQ-CLI-0001
#[test]
fn a_safe_fix_is_applied_and_the_program_then_checks() {
    let root = project("safe", INS_LOCAL);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(read(&root, "src/main.act"), INS_LOCAL.replace("ins value", "erg value"));
    check_passes(&root);
}

/// REQ-CLI-0001
#[test]
fn a_review_fix_is_listed_and_never_applied() {
    let root = project("review", SAFE_THEN_REVIEW);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let fixed = read(&root, "src/main.act");
    assert!(fixed.contains("erg a: Int = 1;"), "the safe fix is applied: {fixed}");
    assert!(fixed.contains("bump(value: abs a)"), "the review fix is not applied: {fixed}");
    let text = stdout(&output);
    assert!(text.contains("review fixes left (not applied):"), "{text}");
    assert!(text.contains("E1016 src/main.act:12:21: use `ins`"), "{text}");
}

/// The fix writes what the callee of the call declares: here the method of the role that takes the
/// receiver, and not the verb of its name, whose participant is handed over.
/// REQ-CLI-0001, REQ-CG-0095
#[test]
fn a_fix_of_an_argument_follows_the_callee_that_the_call_takes() {
    const CALL: &str = "take(self: abs c, other: abs d)";
    let source = |call: &str| {
        format!(
            "struct Cell {{\n    n: Int,\n}}\n\nrole Take {{\n    \
             verb take(abs self: Self, abs other: Buffer) -> Int;\n}}\n\nperform Take for Cell {{\n    \
             verb take(abs self: Cell, abs other: Buffer) -> Int {{\n        return self.n;\n    }}\n}}\n\n\
             verb take(dat others: Buffer) -> Int {{\n    return buffer_length(buffer: abs others);\n}}\n\n\
             verb main() -> Int {{\n    erg c = Cell {{ n: 1, }};\n    erg d = Buffer[4];\n    \
             return {call} + take(others: dat Buffer[2]);\n}}\n"
        )
    };
    for (label, call) in
        [("role", "take(self: abs c, other: d)"), ("label", "take(self: abs c, othr: abs d)")]
    {
        let root = project(label, &source(call));
        let output = actus(&root, &["fix"]);
        assert_eq!(output.status.code(), Some(0), "{label}: {}", stderr(&output));
        assert_eq!(read(&root, "src/main.act"), source(CALL), "{label}");
        check_passes(&root);
    }
}

/// REQ-CLI-0001
#[test]
fn the_arguments_are_those_of_check() {
    let root = project("arguments", INS_LOCAL);
    let output = actus(&root, &["fix", "src/main.act", "--strict", "--dry-run"]);
    assert!(stdout(&output).contains("would apply 1 fix in 1 round"), "{}", stdout(&output));
    assert_eq!(read(&root, "src/main.act"), INS_LOCAL, "--dry-run writes nothing");
    let output = actus(&root, &["fix", "--unknown"]);
    assert_eq!(output.status.code(), Some(2));
    let output = actus(&root, &["fix", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).contains("--dry-run"));
}

/// REQ-CLI-0002
#[test]
fn several_errors_in_several_verbs_are_fixed_over_rounds() {
    let root = project("rounds", TWO_VERBS);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(read(&root, "src/main.act"), TWO_VERBS_FIXED);
    let text = stdout(&output);
    assert!(text.contains("round 1: E1151 src/main.act:2:5"), "{text}");
    assert!(text.contains("round 2: E1151 src/main.act:7:5"), "{text}");
    assert!(text.contains("applied 2 fixes in 2 rounds"), "{text}");
}

/// REQ-CLI-0002
#[test]
fn the_result_is_the_same_over_files_and_runs() {
    let mut results = Vec::new();
    for name in ["order-a", "order-b"] {
        let root = project(
            name,
            "import util;\n\nverb main() -> Int {\n    ins x: Int = 1;\n    return util::add(left: x, right: 2);\n}\n",
        );
        write(&root, "src/util/util.act", "open ops;\n");
        write(
            &root,
            "src/util/ops.act",
            "open verb add(erg left: Int, erg right: Int) -> Int {\n    ins sum: Int = 0;\n    sum = left + right;\n    return sum;\n}\n",
        );
        let output = actus(&root, &["fix"]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        results.push((read(&root, "src/main.act"), read(&root, "src/util/ops.act")));
    }
    assert_eq!(results[0], results[1]);
    assert!(results[0].0.contains("erg x: Int"), "{}", results[0].0);
    assert!(results[0].1.contains("erg sum: Int"), "{}", results[0].1);
}

/// REQ-CLI-0003
#[test]
fn a_fixed_project_holds_no_temporary_file() {
    let root = project("no-temporary", TWO_VERBS);
    actus(&root, &["fix"]);
    let names: Vec<_> = fs::read_dir(root.join("src"))
        .expect("read src")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("main.act")]);
}

/// REQ-CLI-0004
#[test]
fn dry_run_prints_the_unified_diff_and_writes_nothing() {
    let root = project("dry-run", TWO_VERBS);
    let output = actus(&root, &["fix", "--dry-run"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(read(&root, "src/main.act"), TWO_VERBS);
    let expected = "--- a/src/main.act\n+++ b/src/main.act\n@@ -1,10 +1,10 @@\n verb first() -> Int {\n-    ins a: Int = 1;\n+    erg a: Int = 1;\n     return a;\n }\n \n verb second() -> Int {\n-    ins b: Int = 2;\n+    erg b: Int = 2;\n     return b;\n }\n \n";
    assert!(stdout(&output).contains(expected), "{}", stdout(&output));
}

/// REQ-CLI-0004, REQ-CLI-0006
#[test]
fn dry_run_prints_the_diagnostics_that_would_remain() {
    let root = project("dry-run-remaining", SAFE_THEN_REVIEW);
    let output = actus(&root, &["fix", "--dry-run"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(read(&root, "src/main.act"), SAFE_THEN_REVIEW);
    assert!(stderr(&output).contains("E1016"), "{}", stderr(&output));
}

/// REQ-CLI-0005
#[test]
fn the_manifest_and_the_lockfile_are_never_written() {
    let root = project("manifest", TWO_VERBS);
    assert_eq!(actus(&root, &["lock"]).status.code(), Some(0));
    let lock = read(&root, "Actus.lock");
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(read(&root, "Actus.lock"), lock);
    assert_eq!(read(&root, "Actus.toml"), MANIFEST);
}

/// A project `app` that depends on the package `foo` beside it; `foo` and
/// `app` both hold an `ins` local, which has a safe fix.
fn dependency_project(name: &str) -> PathBuf {
    dependency_project_at(name, "foo", "../foo")
}

/// Like `dependency_project`, with the dependency at `directory` below the
/// base directory, written in the manifest of `app` as `path`.
fn dependency_project_at(name: &str, directory: &str, path: &str) -> PathBuf {
    let base = scratch(name);
    write(
        &base,
        "app/Actus.toml",
        &format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = {{ path = \"{path}\" }}\n"
        ),
    );
    write(
        &base,
        "app/src/main.act",
        "import foo;\n\nverb main() -> Int {\n    ins x: Int = 1;\n    return foo::add(left: x, right: 2);\n}\n",
    );
    write(
        &base,
        &format!("{directory}/Actus.toml"),
        "[package]\nname = \"foo\"\nversion = \"1.2.0\"\nkind = \"library\"\n",
    );
    write(&base, &format!("{directory}/src/lib.act"), "open foo;\n");
    write(&base, &format!("{directory}/src/foo/foo.act"), "open ops;\n");
    write(
        &base,
        &format!("{directory}/src/foo/ops.act"),
        "open verb add(erg left: Int, erg right: Int) -> Int {\n    ins sum: Int = 0;\n    sum = left + right;\n    return sum;\n}\n",
    );
    let output = actus(&base.join("app"), &["lock"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    base
}

/// REQ-CLI-0005, REQ-CLI-0010
#[test]
fn a_dependency_source_is_listed_and_never_written() {
    let base = dependency_project("dependency");
    let app = base.join("app");
    let lock = read(&app, "Actus.lock");
    let dependency = read(&base, "foo/src/foo/ops.act");
    let output = actus(&app, &["fix"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(read(&app, "src/main.act").contains("erg x: Int"), "the project's own fix is applied");
    assert_eq!(read(&base, "foo/src/foo/ops.act"), dependency, "the dependency is not written");
    assert_eq!(read(&app, "Actus.lock"), lock);
    let text = stdout(&output);
    assert!(text.contains("not written (belongs to another package):"), "{text}");
    assert!(text.contains("foo/src/foo/ops.act:2:5: declare it with `erg`"), "{text}");
    assert!(text.ends_with("changed files:\n  src/main.act: 1 fix\n"), "{text}");
}

/// REQ-CLI-0010
#[test]
fn a_dependency_inside_the_project_directory_is_never_written() {
    let base = dependency_project_at("dependency-inside", "app/vendor/foo", "vendor/foo");
    let app = base.join("app");
    let dependency = read(&app, "vendor/foo/src/foo/ops.act");
    let lock = read(&app, "Actus.lock");
    let output = actus(&app, &["fix"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(read(&app, "vendor/foo/src/foo/ops.act"), dependency);
    assert_eq!(read(&app, "Actus.lock"), lock);
    assert!(read(&app, "src/main.act").contains("erg x: Int"));
    assert!(stdout(&output).contains("vendor/foo/src/foo/ops.act:2:5"), "{}", stdout(&output));
}

/// REQ-CLI-0006
#[test]
fn the_exit_status_is_zero_without_a_diagnostic_and_one_with_one() {
    let root = project("status-clean", "verb main() {}\n");
    assert_eq!(actus(&root, &["fix"]).status.code(), Some(0));
    assert_eq!(actus(&root, &["fix", "--dry-run"]).status.code(), Some(0));
    let root = project("status-remaining", SAFE_THEN_REVIEW);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(1));
    let errors = stderr(&output);
    assert!(errors.contains("error[E1016]"), "{errors}");
    assert!(errors.contains("actus explain E1016"), "the explain hint follows: {errors}");
}

/// REQ-CLI-0011
#[test]
fn the_human_output_ends_with_the_changed_files_and_their_counts() {
    let root = project("files", TWO_VERBS);
    let output = actus(&root, &["fix"]);
    assert!(
        stdout(&output).ends_with("changed files:\n  src/main.act: 2 fixes\n"),
        "{}",
        stdout(&output)
    );
    let root = project("files-dry", TWO_VERBS);
    let output = actus(&root, &["fix", "--dry-run"]);
    assert!(
        stdout(&output).ends_with("files that would change:\n  src/main.act: 2 fixes\n"),
        "{}",
        stdout(&output)
    );
}

/// REQ-CLI-0007
#[test]
fn the_json_document_has_the_rounds_the_files_and_no_standard_error() {
    let root = project("json", SAFE_THEN_REVIEW);
    let output = actus(&root, &["fix", "--format", "json"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stderr(&output), "");
    let document: Value = serde_json::from_slice(&output.stdout).expect("one JSON document");
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["command"], "fix");
    assert_eq!(document["dry_run"], false);
    assert_eq!(document["success"], false);
    let round = &document["rounds"][0];
    assert_eq!(round["round"], 1);
    assert_eq!(round["fixes"][0]["code"], "E1151");
    assert_eq!(round["fixes"][0]["title"], "declare it with `erg`");
    assert_eq!(round["fixes"][0]["edits"][0]["replacement"], "erg");
    assert_eq!(document["review_fixes"][0]["code"], "E1016");
    assert_eq!(document["review_fixes"][0]["title"], "use `ins`");
    assert_eq!(document["files_changed"][0]["fixes"], 1);
    assert_eq!(document["diff"], Value::Null);
    assert_eq!(document["diagnostics"][0]["code"], "E1016");
    assert_eq!(document["unwritten_fixes"], serde_json::json!([]));
}

/// REQ-CLI-0007
#[test]
fn the_json_document_of_a_dry_run_carries_the_diff() {
    let root = project("json-dry", INS_LOCAL);
    let output = actus(&root, &["fix", "--dry-run", "--format", "json"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stderr(&output), "");
    let document: Value = serde_json::from_slice(&output.stdout).expect("one JSON document");
    assert_eq!(document["dry_run"], true);
    assert_eq!(document["success"], true);
    let diff = document["diff"].as_str().expect("a diff");
    assert!(diff.starts_with("--- a/src/main.act\n+++ b/src/main.act\n"), "{diff}");
    assert_eq!(read(&root, "src/main.act"), INS_LOCAL);
}

/// REQ-CLI-0008, REQ-CLI-0009
#[test]
fn a_fix_with_edits_in_two_places_is_applied_as_one_unit_in_one_round() {
    let root = project("unit", DEPENDENT_CALL);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(read(&root, "src/main.act"), DEPENDENT_CALL_FIXED);
    assert!(stdout(&output).contains("applied 1 fix in 1 round"), "{}", stdout(&output));
    check_passes(&root);
}
