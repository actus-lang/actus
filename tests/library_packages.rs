//! ADR-0140: a package with `kind = "library"` is a library. Its root is
//! `src/lib.act`, it has no `verb main`, and the commands that read the entry
//! of a package follow the kind of the package.

#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

const LIBRARY_MANIFEST: &str = "[package]\nname = \"geometry\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nkind = \"library\"\n";
const PROGRAM_MANIFEST: &str =
    "[package]\nname = \"geometry\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const LIBRARY_ROOT: &str =
    "\"\"\"Root of the library.\"\"\"\n\n\"\"\"Re-export the shapes module.\"\"\"\nopen shapes;\n";
const FACADE: &str =
    "\"\"\"The shapes module.\"\"\"\n\n\"\"\"Re-export the area operation.\"\"\"\nopen area;\n";
const AREA: &str = "\"\"\"\nDoubles a length.\n\nInputs: `length` is observed.\nOutputs: twice the length.\nErrors: none.\nSide effects: none.\n\"\"\"\nopen verb double(abs length: Int) -> Int {\n    return length + length;\n}\n";
const AREA_TEST: &str = "\"\"\"\nChecks the doubling.\n\nInputs: none.\nOutputs: zero when correct.\nErrors: none.\nSide effects: none.\n\"\"\"\nmeta test\nverb doubles() -> Int {\n    return double(length: abs 2) - 4;\n}\n";
const UNDOCUMENTED: &str = "open verb stray() -> Int { return 1; }\n";

fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// A project directory with `manifest` and the `files`, relative to its root.
fn project(name: &str, manifest: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-library-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    write(&root, "Actus.toml", manifest);
    for (path, text) in files {
        write(&root, path, text);
    }
    root
}

/// The library of the tests: root, one module with a verb and a test.
fn library(name: &str) -> PathBuf {
    project(
        name,
        LIBRARY_MANIFEST,
        &[
            ("src/lib.act", LIBRARY_ROOT),
            ("src/shapes/shapes.act", FACADE),
            ("src/shapes/area.act", AREA),
            ("src/shapes/tests/area.act", AREA_TEST),
        ],
    )
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
    fs::write(path, text).expect("write file");
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).replace('\\', "/")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).replace('\\', "/")
}

/// REQ-PKG-0060
#[test]
fn a_library_is_checked_from_lib_act_and_needs_no_main_verb() {
    let root = library("check");
    for arguments in [&["check"][..], &["check", "--strict"]] {
        let output = actus(&root, arguments);
        assert!(output.status.success(), "{arguments:?}: {}", stderr(&output));
        assert!(stdout(&output).contains("src/lib.act` successfully"), "{}", stdout(&output));
    }
}

/// REQ-PKG-0060
#[test]
fn a_library_root_that_opens_a_module_that_does_not_exist_is_rejected() {
    let root = library("missing-module");
    write(
        &root,
        "src/lib.act",
        "\"\"\"Root.\"\"\"\n\n\"\"\"Re-export a module.\"\"\"\nopen absent;\n",
    );
    let output = actus(&root, &["check"]);
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert!(stderr(&output).contains("E1101"), "{}", stderr(&output));
    assert!(!stderr(&output).contains("main.act"), "{}", stderr(&output));
}

/// REQ-PKG-0060
#[test]
fn the_check_of_a_library_analyzes_every_module_its_root_opens() {
    let root = library("module-error");
    write(
        &root,
        "src/shapes/area.act",
        &AREA.replace("return length + length;", "return \"wrong\";"),
    );
    for arguments in [&["check"][..], &["check", "src/lib.act"]] {
        let output = actus(&root, arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}: {}", stdout(&output));
        assert!(stderr(&output).contains("E1026"), "{arguments:?}: {}", stderr(&output));
        assert!(stderr(&output).contains("src/shapes/area.act"), "{}", stderr(&output));
    }
}

/// REQ-PKG-0060
#[test]
fn the_strict_check_of_a_library_covers_every_production_file() {
    let root = library("strict-files");
    write(&root, "src/unopened/unopened.act", UNDOCUMENTED);
    let standard = actus(&root, &["check"]);
    assert!(standard.status.success(), "{}", stderr(&standard));
    let strict = actus(&root, &["check", "--strict"]);
    assert_eq!(strict.status.code(), Some(1), "{}", stdout(&strict));
    assert!(stderr(&strict).contains("E1840"), "{}", stderr(&strict));
    assert!(stderr(&strict).contains("unopened"), "{}", stderr(&strict));
}

/// REQ-PKG-0060
#[test]
fn the_tests_of_a_library_are_found_and_run() {
    let root = library("tests");
    let output = actus(&root, &["test", "--strict"]);
    assert!(output.status.success(), "{}{}", stdout(&output), stderr(&output));
    assert!(stdout(&output).contains("test shapes::doubles ... ok"), "{}", stdout(&output));
    write(&root, "src/shapes/tests/area.act", &AREA_TEST.replace("- 4", "- 5"));
    let failing = actus(&root, &["test"]);
    assert_eq!(failing.status.code(), Some(1), "{}", stdout(&failing));
    assert!(stdout(&failing).contains("shapes::doubles ... FAILED"), "{}", stdout(&failing));
}

/// REQ-PKG-0060
#[test]
fn watch_checks_a_library_from_its_root() {
    let root = library("watch");
    let output = actus(&root, &["watch", "--once"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("src/lib.act"), "{}", stdout(&output));
}

/// REQ-PKG-0060
#[test]
fn a_source_root_other_than_src_holds_the_root_file_of_a_library() {
    let root = project(
        "source-root",
        &format!("{LIBRARY_MANIFEST}source_root = \"code\"\n"),
        &[
            ("code/lib.act", LIBRARY_ROOT),
            ("code/shapes/shapes.act", FACADE),
            ("code/shapes/area.act", AREA),
        ],
    );
    let output = actus(&root, &["check", "--strict"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("code/lib.act` successfully"), "{}", stdout(&output));
}

/// REQ-PKG-0059
#[test]
fn a_program_keeps_main_act_whatever_its_entry_value_is() {
    for entry in ["main", "start"] {
        let manifest = PROGRAM_MANIFEST.replace("\"main\"", &format!("\"{entry}\""));
        let root = project(
            &format!("program-{entry}"),
            &manifest,
            &[
                (
                    "src/main.act",
                    "verb main() -> Int { return 0; }\nverb start() -> Int { return 0; }\n",
                ),
                ("src/lib.act", "open absent;\n"),
            ],
        );
        let output = actus(&root, &["check"]);
        assert!(output.status.success(), "{entry}: {}", stderr(&output));
        assert!(stdout(&output).contains("src/main.act` successfully"), "{}", stdout(&output));
    }
}

/// REQ-PKG-0059
#[test]
fn a_program_without_main_act_is_still_not_a_library() {
    let root = project("program-without-main", PROGRAM_MANIFEST, &[("src/lib.act", LIBRARY_ROOT)]);
    let output = actus(&root, &["check"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("E1105"), "{}", stderr(&output));
    assert!(stderr(&output).contains("main.act"), "{}", stderr(&output));
}

/// REQ-PKG-0061, REQ-PKG-0065
#[test]
fn run_and_build_refuse_a_library_with_e1807_before_building_anything() {
    let root = library("refuse");
    for (arguments, action) in [
        (&["run"][..], "run"),
        (&["build"], "build"),
        (&["build", "--emit", "exe"], "build"),
        (&["watch", "--once", "--build"], "build"),
    ] {
        let output = actus(&root, arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}: {}", stdout(&output));
        let message = stderr(&output);
        let line = message.lines().next().expect("a line");
        assert!(line.ends_with(&format!(
            "Actus.toml: error[E1807] at 5:8: `geometry` is a library (kind = \"library\"): it has no main verb to {action}"
        )), "{arguments:?}: {message}");
        // `actus watch` prints no explain hint (it is not in ADR-0123).
        assert_eq!(message.contains("actus explain E1807"), arguments[0] != "watch", "{message}");
        // `actus watch` announces the file it watches; nothing else is printed.
        assert!(!stdout(&output).contains("built"), "{arguments:?}: {}", stdout(&output));
    }
    assert!(!root.join("target").exists(), "nothing is built");
}

/// REQ-PKG-0059
#[test]
fn the_package_kind_is_program_or_library_and_a_library_has_no_entry() {
    let program = |kind: &str| {
        let manifest = format!("{PROGRAM_MANIFEST}{kind}");
        project("kinds", &manifest, &[("src/main.act", "verb main() -> Int { return 0; }\n")])
    };
    let accepted = actus(&program("kind = \"program\"\n"), &["check"]);
    assert!(accepted.status.success(), "{}", stderr(&accepted));
    let unknown = actus(&program("kind = \"app\"\n"), &["check"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(
        stderr(&unknown).contains(
            "error[E1800] at 6:8: unsupported package kind `app`; expected `program` or `library`"
        ),
        "{}",
        stderr(&unknown)
    );
    let library_with_entry = actus(&program("kind = \"library\"\n"), &["check"]);
    assert_eq!(library_with_entry.status.code(), Some(1));
    assert!(
        stderr(&library_with_entry).contains("error[E1800] at 5:9: a library has no entry verb"),
        "{}",
        stderr(&library_with_entry)
    );
}

/// REQ-PKG-0059
#[test]
fn an_entry_named_lib_is_an_entry_verb_and_not_a_library() {
    let root = project(
        "entry-lib",
        &PROGRAM_MANIFEST.replace("\"main\"", "\"lib\""),
        &[("src/main.act", "verb main() -> Int { return 0; }\nverb lib() -> Int { return 0; }\n")],
    );
    let output = actus(&root, &["check"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("src/main.act` successfully"), "{}", stdout(&output));
}

/// REQ-PKG-0063
#[test]
fn new_lib_creates_a_library_that_passes_the_strict_check_and_tests() {
    let parent = project("new-parent", LIBRARY_MANIFEST, &[]);
    let created = actus(&parent, &["new", "kit", "--lib", "--no-git"]);
    assert!(created.status.success(), "{}", stderr(&created));
    assert!(!stdout(&created).contains("actus run"), "{}", stdout(&created));
    assert_new_library(&parent.join("kit"));
}

/// REQ-PKG-0063
#[test]
fn init_lib_initializes_the_current_directory_as_a_library() {
    let directory = std::env::temp_dir().join(format!("actus-library-init-{}", unique_suffix()));
    fs::create_dir_all(&directory).expect("create directory");
    let created = actus(&directory, &["init", "--lib", "--no-git"]);
    assert!(created.status.success(), "{}", stderr(&created));
    assert_new_library(&directory);
}

fn assert_new_library(root: &Path) {
    let manifest = fs::read_to_string(root.join("Actus.toml")).expect("manifest");
    assert!(manifest.contains("kind = \"library\"\n") && !manifest.contains("entry"), "{manifest}");
    for file in [
        "src/lib.act",
        "src/numbers/numbers.act",
        "src/numbers/increment.act",
        "src/numbers/tests/increment.act",
    ] {
        assert!(root.join(file).is_file(), "{file} is missing");
    }
    assert!(!root.join("src/main.act").exists(), "a library has no main.act");
    let check = actus(root, &["check", "--strict"]);
    assert!(check.status.success(), "{}", stderr(&check));
    let test = actus(root, &["test", "--strict"]);
    assert!(test.status.success(), "{}", stderr(&test));
    assert!(stdout(&test).contains("test numbers::increment_adds_one ... ok"), "{}", stdout(&test));
    let format = actus(root, &["fmt", "--check"]);
    assert!(format.status.success(), "the template is formatted: {}", stderr(&format));
}

/// REQ-PKG-0063
#[test]
fn the_program_template_is_unchanged_by_the_library_template() {
    let parent = project("new-program", LIBRARY_MANIFEST, &[]);
    let created = actus(&parent, &["new", "tool", "--no-git"]);
    assert!(created.status.success(), "{}", stderr(&created));
    let root = parent.join("tool");
    let manifest = fs::read_to_string(root.join("Actus.toml")).expect("manifest");
    assert!(manifest.contains("entry = \"main\"\n"), "{manifest}");
    assert!(root.join("src/main.act").is_file());
    assert!(!root.join("src/lib.act").exists());
    assert!(stdout(&created).contains("actus run"), "{}", stdout(&created));
}

/// REQ-PKG-0060
#[test]
fn the_mcp_check_tool_checks_a_library_from_its_root() {
    let root = library("mcp");
    let messages = [
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"check","arguments":{"strict":true}}}),
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("mcp")
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start actus mcp");
    let mut input = child.stdin.take().expect("standard input");
    for message in &messages {
        writeln!(input, "{message}").expect("write a message");
    }
    drop(input);
    let output = child.wait_with_output().expect("wait for actus mcp");
    let responses: Vec<Value> = String::from_utf8(output.stdout)
        .expect("UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect();
    let document = &responses[1]["result"]["structuredContent"];
    assert_eq!(document["success"], true, "{document}");
    assert_eq!(document["diagnostics"], json!([]));
}
