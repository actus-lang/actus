//! A path dependency is a library package, and never the standard library of the
//! compiler (REQ-PKG-0071, REQ-PKG-0072). The checks run when the dependency graph
//! is built, so `check`, `lock` and `actus mcp` report the same failure on
//! `Actus.toml`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

const BUILD: &str = "[build]\ntarget = \"host\"\nprofile = \"debug\"\nruntime = \"std\"\n";

fn root_of(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-path-library-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    root
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
    fs::write(path, text).expect("write file");
}

fn actus(root: &Path, arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

/// A project whose key `old` names the package `deps/old`, which has the manifest
/// `package_manifest` and the module `old` (`src/old/old.act`) and, when
/// `root_file` is true, the root file `src/lib.act`.
fn project(package_manifest: &str, root_file: bool) -> PathBuf {
    let root = root_of("project");
    write(
        &root,
        "Actus.toml",
        &format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[dependencies]\nold = {{ path = \"deps/old\" }}\n\n{BUILD}"
        ),
    );
    write(
        &root,
        "src/main.act",
        "import old;\n\nverb main() -> Int { return old::frame(length: abs 1); }\n",
    );
    write(&root, "deps/old/Actus.toml", &format!("{package_manifest}\n{BUILD}"));
    write(&root, "deps/old/src/old/old.act", "open body;\n");
    write(
        &root,
        "deps/old/src/old/body.act",
        "\"\"\"Frame.\"\"\"\nopen verb frame(abs length: Int) -> Int { return length + 1; }\n",
    );
    if root_file {
        write(&root, "deps/old/src/lib.act", "open old;\n");
    }
    root
}

const PROGRAM: &str =
    "[package]\nname = \"old\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const LIBRARY: &str =
    "[package]\nname = \"old\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nkind = \"library\"\n";

fn failure(output: &std::process::Output) -> String {
    assert!(!output.status.success());
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// REQ-PKG-0071
///
/// A package that is no library, and has no root file, says what it lacks.
#[test]
fn a_package_that_is_no_library_is_rejected_on_the_manifest_with_what_it_lacks() {
    let root = project(PROGRAM, false);
    let message = failure(&actus(&root, &["check"]));
    assert!(message.contains("Actus.toml: error[E1800]"), "{message}");
    assert!(
        message.contains("dependency `old`: the package at `deps/old` is not a library, so `import old;` has nothing to reach"),
        "{message}"
    );
    assert!(message.contains("declare `kind = \"library\"` in its `[package]`"), "{message}");
    assert!(
        message.contains("add the root file `src/lib.act` that opens its modules"),
        "{message}"
    );
    let _ = fs::remove_dir_all(root);
}

/// REQ-PKG-0071
#[test]
fn a_library_without_a_root_file_lacks_only_the_root_file() {
    let root = project(LIBRARY, false);
    let message = failure(&actus(&root, &["check"]));
    assert!(message.contains("add the root file `src/lib.act`"), "{message}");
    assert!(!message.contains("declare `kind"), "{message}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-PKG-0071
#[test]
fn a_root_file_without_the_library_kind_lacks_only_the_kind() {
    let root = project(PROGRAM, true);
    let message = failure(&actus(&root, &["check"]));
    assert!(message.contains("declare `kind = \"library\"` in its `[package]`"), "{message}");
    assert!(!message.contains("add the root file"), "{message}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-PKG-0071
///
/// `actus lock` fails the same way and writes no lockfile.
#[test]
fn lock_reports_the_same_failure_and_writes_nothing() {
    let root = project(PROGRAM, false);
    let message = failure(&actus(&root, &["lock"]));
    assert!(message.contains("is not a library"), "{message}");
    assert!(!root.join("Actus.lock").exists());
    let _ = fs::remove_dir_all(root);
}

/// REQ-PKG-0071
#[test]
fn a_library_with_a_root_file_is_accepted() {
    let root = project(LIBRARY, true);
    assert!(actus(&root, &["lock"]).status.success());
    let check = actus(&root, &["check"]);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    let _ = fs::remove_dir_all(root);
}

/// REQ-PKG-0071
///
/// The MCP `check` tool reports the failure of the manifest as a diagnostic.
#[test]
fn the_mcp_check_tool_reports_the_same_failure() {
    let root = project(PROGRAM, false);
    let messages = [
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"check","arguments":{}}}),
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("mcp")
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start actus mcp");
    let mut input = child.stdin.take().expect("standard input");
    for message in &messages {
        writeln!(input, "{message}").expect("write a message");
    }
    drop(input);
    let output = child.wait_with_output().expect("wait for actus mcp");
    let text = String::from_utf8(output.stdout).expect("UTF-8 output");
    let response: Value = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("JSON-RPC line"))
        .find(|message| message["id"] == 1)
        .expect("the tool response");
    let report = response["result"]["structuredContent"].to_string();
    assert!(report.contains("E1800") && report.contains("is not a library"), "{report}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-PKG-0072
///
/// The standard library of the compiler needs no entry, whatever the key.
#[test]
fn the_standard_library_of_the_compiler_is_no_path_dependency() {
    let std_package = Path::new(env!("CARGO_MANIFEST_DIR")).join("library/std");
    for key in ["io", "std"] {
        let root = root_of("std");
        write(
            &root,
            "Actus.toml",
            &format!(
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[dependencies]\n{key} = {{ path = {} }}\n\n{BUILD}",
                toml::Value::String(std_package.display().to_string())
            ),
        );
        write(&root, "src/main.act", "verb main() -> Int { return 0; }\n");
        let message = failure(&actus(&root, &["check"]));
        assert!(message.contains("error[E1800]"), "{message}");
        assert!(message.contains("`runtime = \"std\"` supplies `std::<module>`"), "{message}");
        let _ = fs::remove_dir_all(root);
    }
}
