//! `actus mcp --root <dir>` (ADR-0127): the server root given on the command
//! line, for clients that cannot set the working directory of the server.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

const MANIFEST: &str =
    "[package]\nname = \"served\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
/// `data` is used after the call on line 5 moved it.
const MOVED_MAIN: &str = "verb take(dat bytes: Buffer) {\n}\nverb main() {\n    erg data = Buffer[2];\n    take(bytes: dat data);\n    take(bytes: dat data);\n}\n";

fn temp_directory(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let unique = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let directory = std::env::temp_dir().join(format!("actus-mcp-root-{name}-{unique}"));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).expect("create the test directory");
    directory
}

/// A project below a fresh directory, and a second directory beside it to
/// start the server in.
fn project_and_elsewhere(name: &str) -> (PathBuf, PathBuf) {
    let parent = temp_directory(name);
    let project = parent.join("project");
    fs::create_dir_all(project.join("src")).expect("create src");
    fs::write(project.join("Actus.toml"), MANIFEST).expect("write the manifest");
    fs::write(project.join("src/main.act"), MOVED_MAIN).expect("write main");
    let elsewhere = parent.join("elsewhere");
    fs::create_dir_all(&elsewhere).expect("create elsewhere");
    (project, elsewhere)
}

fn message(id: u64, method: &str, params: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

/// Starts `actus mcp` with `arguments` in `directory`, writes `lines`, closes
/// standard input and waits.
fn run(directory: &Path, arguments: &[&str], lines: &[String]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("mcp")
        .args(arguments)
        .current_dir(directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start actus mcp");
    let mut input = child.stdin.take().expect("standard input");
    for line in lines {
        writeln!(input, "{line}").expect("write a message");
    }
    drop(input);
    child.wait_with_output().expect("wait for actus mcp")
}

/// The result of one `check` call with `arguments` to a server started with
/// `--root root` in `directory`.
fn check_with_root(directory: &Path, root: &str, arguments: &Value) -> Value {
    let lines = [
        message(0, "initialize", &json!({ "protocolVersion": "2025-06-18", "capabilities": {} })),
        message(1, "tools/call", &json!({ "name": "check", "arguments": arguments })),
    ];
    let output = run(directory, &["--root", root], &lines);
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout).expect("UTF-8");
    let last = stdout.lines().last().expect("a response");
    serde_json::from_str::<Value>(last).expect("JSON")["result"].clone()
}

fn refused(arguments: &[&str], directory: &Path) -> String {
    let output = run(directory, arguments, &[]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "nothing is served");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// REQ-CLI-0024
#[test]
fn root_serves_the_project_it_names_from_another_directory() {
    let (project, elsewhere) = project_and_elsewhere("serves");
    let root = project.to_str().expect("path");
    let result = check_with_root(&elsewhere, root, &json!({ "path": "src/main.act" }));
    assert_eq!(result["isError"], false, "{result}");
    let document = &result["structuredContent"];
    let codes: Vec<&str> = document["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter()
        .filter_map(|diagnostic| diagnostic["code"].as_str())
        .collect();
    assert_eq!(codes, ["E1005"], "the use after the move is reported: {document}");
}

/// REQ-CLI-0024
#[test]
fn a_relative_root_is_relative_to_the_current_directory() {
    let (project, _) = project_and_elsewhere("relative");
    let parent = project.parent().expect("parent");
    let result = check_with_root(parent, "project", &json!({ "path": "src/main.act" }));
    assert_eq!(result["isError"], false, "{result}");
}

/// REQ-CLI-0024
#[test]
fn root_confines_the_tools_to_the_directory_it_names() {
    let (project, elsewhere) = project_and_elsewhere("confines");
    fs::write(elsewhere.join("Actus.toml"), MANIFEST).expect("a manifest outside");
    let root = project.to_str().expect("path");
    let result = check_with_root(&elsewhere, root, &json!({ "path": "../elsewhere" }));
    assert_eq!(result["isError"], true, "{result}");
    let text = result["content"][0]["text"].as_str().expect("text");
    assert!(text.contains("outside the server root"), "{text}");
    assert!(text.contains("project"), "the root is named: {text}");
}

/// REQ-CLI-0024
#[test]
fn root_must_name_a_directory_that_exists_and_be_given_once_with_a_value() {
    let (project, elsewhere) = project_and_elsewhere("refused");
    let missing = refused(&["--root"], &elsewhere);
    assert!(missing.contains("missing value after `--root`"), "{missing}");
    let root = project.to_str().expect("path");
    let twice = refused(&["--root", root, "--root", root], &elsewhere);
    assert!(twice.contains("duplicate `--root` option"), "{twice}");
    let absent = refused(&["--root", "no-such-directory"], &elsewhere);
    assert!(absent.contains("`--root no-such-directory` is not a directory"), "{absent}");
    let file = project.join("Actus.toml");
    let not_directory = refused(&["--root", file.to_str().expect("path")], &elsewhere);
    assert!(not_directory.contains("is not a directory"), "{not_directory}");
    let positional = refused(&["project"], &elsewhere);
    assert!(positional.contains("unexpected argument `project`"), "{positional}");
}
