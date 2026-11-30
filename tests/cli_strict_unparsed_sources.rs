//! ADR-0041 and ADR-0109: strict mode reports a production file that does not
//! lex or parse, with the diagnostics `check` gives for it, instead of
//! skipping it. The file is read through the compilation session, so a file
//! the plan already parsed is reported once.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const ENTRY: &str = "\"\"\"Entry point of the fixture; it returns the exit status 0.\"\"\"\nverb main() -> Int { return 0; }\n";
const BROKEN_PARAMETER: &str = "verb helper(x) {\n}\n";
const PARSE_MESSAGE: &str = "error[E0003] at 1:13: expected parameter role (`erg`, `abs`, `dat`, or `ins`), found identifier `x`";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("actus-strict-unparsed-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create fixture");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"strict-unparsed\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("Actus.lock"), "lockfile_version = 3\nruntime = \"core\"\npackage = []\n")
        .expect("write lockfile");
    for (path, source) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("source parent")).expect("create directory");
        fs::write(path, source).expect("write source");
    }
    root
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).replace('\\', "/")
}

/// The lines of `report` that name `file` as the file of an error, with the
/// directory part of the path ignored (the commands spell the root alike or
/// as `./src`, and compare by component).
fn lines_for(report: &str, file: &str) -> Vec<String> {
    report
        .lines()
        .filter_map(|line| {
            let (path, rest) = line.split_once(": error[")?;
            Path::new(path).ends_with(file).then(|| format!("error[{rest}"))
        })
        .collect()
}

#[test]
fn strict_check_reports_the_parse_error_of_an_unimported_file() {
    let root = project("check", &[("src/main.act", ENTRY), ("src/extra.act", BROKEN_PARAMETER)]);
    let output = actus(&root, &["check", "--strict"]);
    let report = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "stderr: {report}");
    assert_eq!(lines_for(&report, "src/extra.act"), vec![PARSE_MESSAGE.to_owned()], "{report}");
    // It is what `check` reports for the file named as the entry.
    let direct = stderr(&actus(&root, &["check", "src/extra.act"]));
    assert_eq!(lines_for(&direct, "src/extra.act"), lines_for(&report, "src/extra.act"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn strict_check_lists_the_unparsed_file_in_the_json_document() {
    let root = project("json", &[("src/main.act", ENTRY), ("src/extra.act", BROKEN_PARAMETER)]);
    let output = actus(&root, &["check", "--strict", "--format", "json"]);
    assert_eq!(output.status.code(), Some(1), "stderr: {}", stderr(&output));
    let document: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("the check document is JSON");
    let diagnostics = document["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics.len(), 1, "{document}");
    assert_eq!(diagnostics[0]["code"], "E0003");
    assert_eq!(diagnostics[0]["start"]["line"], 1);
    assert_eq!(diagnostics[0]["start"]["column"], 13);
    let path = diagnostics[0]["source_path"].as_str().expect("source path");
    assert!(Path::new(path).ends_with("src/extra.act"), "{path}");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn check_without_strict_does_not_look_at_an_unimported_file() {
    let root = project("standard", &[("src/main.act", ENTRY), ("src/extra.act", BROKEN_PARAMETER)]);
    let output = actus(&root, &["check"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn strict_build_reports_the_parse_error_of_an_unimported_file() {
    let root = project("build", &[("src/main.act", ENTRY), ("src/extra.act", BROKEN_PARAMETER)]);
    let output = actus(&root, &["build", "--strict", "--emit", "obj", "-o", "out.o"]);
    let report = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "stderr: {report}");
    assert_eq!(lines_for(&report, "src/extra.act"), vec![PARSE_MESSAGE.to_owned()], "{report}");
    assert!(!root.join("out.o").exists());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn strict_test_reports_the_parse_error_of_an_unimported_file() {
    let root = project(
        "test",
        &[
            ("src/main.act", ENTRY),
            ("src/extra.act", BROKEN_PARAMETER),
            ("tests/a.act", "meta test\nverb passes() -> Int {\n    return 0;\n}\n"),
        ],
    );
    let output = actus(&root, &["test", "--strict"]);
    let report = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "stderr: {report}");
    assert_eq!(lines_for(&report, "src/extra.act"), vec![PARSE_MESSAGE.to_owned()], "{report}");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_broken_imported_file_is_reported_once() {
    let main = format!("import helper;\n\n{ENTRY}");
    let root =
        project("imported", &[("src/main.act", &main), ("src/helper.act", BROKEN_PARAMETER)]);
    for arguments in [vec!["check", "--strict"], vec!["check"]] {
        let report = stderr(&actus(&root, &arguments));
        let lines = lines_for(&report, "src/helper.act");
        assert_eq!(lines.len(), 1, "{arguments:?}: {report}");
        assert_eq!(lines[0], PARSE_MESSAGE);
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn strict_check_reports_a_lexical_error_of_an_unimported_file() {
    let root = project(
        "lexical",
        &[("src/main.act", ENTRY), ("src/extra.act", "const GREETING: Text = \"open\n")],
    );
    let output = actus(&root, &["check", "--strict"]);
    let report = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "stderr: {report}");
    let direct = stderr(&actus(&root, &["check", "src/extra.act"]));
    let lines = lines_for(&report, "src/extra.act");
    assert!(!lines.is_empty(), "{report}");
    assert!(lines[0].starts_with("error[E0002]"), "{report}");
    assert_eq!(lines, lines_for(&direct, "src/extra.act"), "{report}");
    let _ = fs::remove_dir_all(root);
}
