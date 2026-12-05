//! Bug #139: `actus check` and `actus watch` never write to the project. A
//! needed `Actus.lock` that is missing is the `E1800` failure
//! "Actus.lock is missing", as it is for `build`, `run`, `test` and
//! `publish`. `fmt` and `conformance` neither write nor fail on it. Only
//! `actus lock`, `actus new` and `actus init` write it.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

const MAIN: &str = "\"\"\"Entry point of the lockfile policy fixture.\"\"\"\nverb main() {}\n";
const MISSING_MESSAGE: &str = "Actus.lock is missing; run `actus lock` to create it";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, manifest_tail: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-lock-policy-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create source directory");
    let manifest = format!(
        "[package]\nname = \"policy\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n{manifest_tail}"
    );
    fs::write(root.join("Actus.toml"), manifest).expect("write manifest");
    fs::write(root.join("src/main.act"), MAIN).expect("write entry");
    root
}

fn std_project(name: &str) -> PathBuf {
    project(name, "\n[build]\nruntime = \"std\"\n")
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn lock_path(root: &Path) -> PathBuf {
    root.join("Actus.lock")
}

/// Asserts that `reported` names the same file as `expected`, which need not
/// exist: the names must be equal and the directories the same after
/// resolving links, since a temporary directory can be reached through a
/// link (`/var` is `/private/var` on macOS).
fn assert_same_location(reported: &Path, expected: &Path) {
    assert_eq!(reported.file_name(), expected.file_name(), "{}", reported.display());
    let directory = |path: &Path| {
        fs::canonicalize(path.parent().expect("a parent directory")).expect("the directory exists")
    };
    assert_eq!(directory(reported), directory(expected), "{}", reported.display());
}

/// Asserts that the command failed with the missing-lockfile report on
/// `Actus.lock` and that nothing was written.
fn assert_missing_lockfile(root: &Path, output: &Output) {
    let stderr = stderr(output);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    // The report names `Actus.lock`; an explicit input path may make it relative.
    let expected = format!("Actus.lock: error[E1800]: {MISSING_MESSAGE}");
    assert!(stderr.contains(&expected), "{stderr}");
    assert!(!lock_path(root).exists(), "the command wrote Actus.lock");
}

#[test]
fn check_of_a_std_project_without_a_lockfile_fails_and_writes_nothing() {
    let root = std_project("std-check");
    assert_missing_lockfile(&root, &actus(&root, &["check"]));
}

#[test]
fn strict_check_of_a_std_project_without_a_lockfile_fails_and_writes_nothing() {
    let root = std_project("std-strict");
    assert_missing_lockfile(&root, &actus(&root, &["check", "--strict"]));
}

#[test]
fn check_of_an_explicit_module_file_without_a_lockfile_fails_and_writes_nothing() {
    let root = std_project("std-file");
    assert_missing_lockfile(&root, &actus(&root, &["check", "src/main.act"]));
}

#[test]
fn json_check_reports_the_missing_lockfile_on_the_lockfile_without_a_span() {
    let root = std_project("std-json");
    let output = actus(&root, &["check", "--format", "json"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let document: Value = serde_json::from_slice(&output.stdout).expect("a JSON document");
    let diagnostic = &document["diagnostics"][0];
    assert_eq!(document["diagnostics"].as_array().map(Vec::len), Some(1), "{document}");
    assert_eq!(diagnostic["code"], "E1800");
    assert_eq!(diagnostic["message"], MISSING_MESSAGE);
    assert_eq!(diagnostic["phase"], "configuration");
    assert_eq!(diagnostic["span"], Value::Null);
    let reported = Path::new(diagnostic["source_path"].as_str().expect("a source path"));
    assert_same_location(reported, &lock_path(&root));
    assert!(!lock_path(&root).exists(), "the command wrote Actus.lock");
}

#[test]
fn check_with_stdin_path_without_a_lockfile_fails_and_writes_nothing() {
    let root = std_project("std-stdin");
    let mut child = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", "--stdin-path", "src/main.act"])
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn actus");
    child.stdin.take().expect("stdin").write_all(MAIN.as_bytes()).expect("write overlay");
    let output = child.wait_with_output().expect("wait for actus");
    assert_missing_lockfile(&root, &output);
}

#[test]
fn check_of_a_core_project_without_dependencies_needs_no_lockfile() {
    let root = project("core-plain", "");
    let output = actus(&root, &["check"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!lock_path(&root).exists(), "check wrote Actus.lock");
    let strict = actus(&root, &["check", "--strict"]);
    assert!(strict.status.success(), "{}", stderr(&strict));
    assert!(!lock_path(&root).exists(), "strict check wrote Actus.lock");
}

#[test]
fn limitless_source_limits_need_a_lockfile() {
    let root = project("core-limitless", "source_limits = \"limitless\"\n");
    assert_missing_lockfile(&root, &actus(&root, &["check"]));
}

#[test]
fn a_dependency_needs_a_lockfile() {
    let root = project("core-dependency", "\n[dependencies]\nhelper = { path = \"../helper\" }\n");
    let helper = root.with_file_name(format!("helper-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&helper);
    fs::create_dir_all(helper.join("src")).expect("create helper sources");
    fs::write(
        helper.join("Actus.toml"),
        "[package]\nname = \"helper\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nkind = \"library\"\n",
    )
    .expect("write helper manifest");
    fs::write(helper.join("src/lib.act"), "open helper;\n").expect("write helper root file");
    fs::write(helper.join("src/helper.act"), "\"\"\"Facade of the helper.\"\"\"\n")
        .expect("write helper source");
    let manifest = fs::read_to_string(root.join("Actus.toml")).expect("read manifest");
    let manifest =
        manifest.replace("path = \"../helper\"", &format!("path = '{}'", helper.display()));
    fs::write(root.join("Actus.toml"), manifest).expect("write manifest");
    assert_missing_lockfile(&root, &actus(&root, &["check"]));
    let _ = fs::remove_dir_all(helper);
}

#[test]
fn lock_then_check_passes() {
    let root = std_project("lock-then-check");
    let lock = actus(&root, &["lock"]);
    assert!(lock.status.success(), "{}", stderr(&lock));
    assert!(lock_path(&root).is_file());
    let check = actus(&root, &["check"]);
    assert!(check.status.success(), "{}", stderr(&check));
}

#[test]
fn an_out_of_date_lockfile_is_still_the_out_of_date_error() {
    let root = std_project("stale");
    fs::write(
        lock_path(&root),
        "lockfile_version = 4\nruntime = \"core\"\n[[package]]\nname = \"extra\"\nversion = \"1.0.0\"\n",
    )
    .expect("write lockfile");
    let output = actus(&root, &["check"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("Actus.lock: error[E1800]: Actus.lock is out of date"));
}

#[test]
fn watch_once_without_a_lockfile_fails_like_check() {
    let root = std_project("watch");
    let output = actus(&root, &["watch", "--once"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(stderr(&output).contains(MISSING_MESSAGE), "{}", stderr(&output));
    assert!(!lock_path(&root).exists(), "watch wrote Actus.lock");
}

#[test]
fn publish_without_a_lockfile_fails_and_writes_nothing() {
    let root = std_project("publish");
    let output = actus(&root, &["publish", "--registry", "registry", "--cache", "cache"]);
    assert_missing_lockfile(&root, &output);
}

#[test]
fn build_without_a_lockfile_fails_and_writes_nothing() {
    let root = std_project("build");
    assert_missing_lockfile(&root, &actus(&root, &["build", "--emit", "obj"]));
}

#[test]
fn run_without_a_lockfile_fails_and_writes_nothing() {
    let root = std_project("run");
    assert_missing_lockfile(&root, &actus(&root, &["run"]));
}

fn add_smoke_test(root: &Path) {
    fs::create_dir_all(root.join("tests")).expect("create tests directory");
    fs::write(root.join("tests/smoke.act"), "meta test\nverb smoke() -> Int { return 0; }\n")
        .expect("write test");
}

#[test]
fn test_without_a_lockfile_fails_and_writes_nothing() {
    let root = std_project("test");
    add_smoke_test(&root);
    assert_missing_lockfile(&root, &actus(&root, &["test"]));
}

#[test]
fn strict_build_and_test_without_a_lockfile_fail_and_write_nothing() {
    let root = std_project("strict-build");
    add_smoke_test(&root);
    assert_missing_lockfile(&root, &actus(&root, &["build", "--strict", "--emit", "obj"]));
    assert_missing_lockfile(&root, &actus(&root, &["test", "--strict"]));
}

#[test]
fn build_after_lock_works() {
    let root = std_project("build-after-lock");
    assert!(actus(&root, &["lock"]).status.success());
    let output = actus(&root, &["build", "--emit", "obj"]);
    assert!(output.status.success(), "{}", stderr(&output));
}

#[cfg(unix)]
#[test]
fn run_and_test_after_lock_work() {
    let root = std_project("run-after-lock");
    add_smoke_test(&root);
    assert!(actus(&root, &["lock"]).status.success());
    let run = actus(&root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    let test = actus(&root, &["test"]);
    assert!(test.status.success(), "{}", stderr(&test));
}

#[test]
fn fmt_without_a_lockfile_neither_writes_nor_fails() {
    let root = std_project("fmt");
    let output = actus(&root, &["fmt", "--check"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!lock_path(&root).exists(), "fmt wrote Actus.lock");
}

#[test]
fn conformance_without_a_lockfile_neither_writes_nor_fails() {
    let root = std_project("conformance");
    let output = actus(&root, &["conformance"]);
    assert!(!stderr(&output).contains(MISSING_MESSAGE), "{}", stderr(&output));
    assert!(!lock_path(&root).exists(), "conformance wrote Actus.lock");
}

#[test]
fn new_writes_the_lockfile_and_check_passes_at_once() {
    let root = std::env::temp_dir().join(format!("actus-lock-policy-new-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let created = actus(Path::new("."), &["new", root.to_str().unwrap(), "--no-git"]);
    assert!(created.status.success(), "{}", stderr(&created));
    assert!(lock_path(&root).is_file(), "new did not write Actus.lock");
    let check = actus(&root, &["check"]);
    assert!(check.status.success(), "{}", stderr(&check));
    let strict = actus(&root, &["check", "--strict"]);
    assert!(strict.status.success(), "{}", stderr(&strict));
}

#[test]
fn init_writes_the_lockfile_and_check_passes_at_once() {
    let root = std::env::temp_dir().join(format!("actus-lock-policy-init-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create directory");
    let created = actus(&root, &["init", "--no-git"]);
    assert!(created.status.success(), "{}", stderr(&created));
    assert!(lock_path(&root).is_file(), "init did not write Actus.lock");
    let check = actus(&root, &["check"]);
    assert!(check.status.success(), "{}", stderr(&check));
}

#[test]
fn new_with_the_core_runtime_writes_no_lockfile() {
    let root = std::env::temp_dir().join(format!("actus-lock-policy-core-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let created =
        actus(Path::new("."), &["new", root.to_str().unwrap(), "--no-git", "--runtime", "core"]);
    assert!(created.status.success(), "{}", stderr(&created));
    assert!(!lock_path(&root).exists());
    let check = actus(&root, &["check"]);
    assert!(check.status.success(), "{}", stderr(&check));
}
