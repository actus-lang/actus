//! BUG-0179: a diagnostic about a type name written inside the type arguments
//! of another type points at that name, at every depth, and not at the start
//! of the enclosing type or of the statement. The text output, the JSON output
//! and the language server (tests/lsp/package_analysis.rs) carry the span.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, sources: &[(&str, &str)]) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("actus-type-argument-spans-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create fixture");
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"spans-{name}\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n"
        ),
    )
    .expect("write manifest");
    fs::write(root.join("Actus.lock"), "lockfile_version = 4\nruntime = \"core\"\npackage = []\n")
        .expect("write lockfile");
    for (path, source) in sources {
        let path = root.join("src").join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, source).expect("write source");
    }
    root
}

/// Module `b` imports module `a`, which exports the enum `Fault`, without
/// `open`, so an unqualified `Fault` in `b/g.act` is `E1119` (REQ-MOD-0002).
fn plain_import_project(name: &str, g: &str) -> PathBuf {
    project(
        name,
        &[
            ("main.act", "import { b };\nverb main() -> Int { return b::via_b(); }\n"),
            ("a/a.act", "open fault;\n"),
            ("a/fault.act", "open enum Fault { Bad, }\n"),
            ("b/b.act", "open g;\n"),
            ("b/g.act", g),
        ],
    )
}

/// Module `m`, imported as a namespace, declares the enum `Secret` without
/// `open`, so `Secret` in `main.act` is the private declaration `E1109`.
fn private_type_project(name: &str, main: &str) -> PathBuf {
    project(
        name,
        &[
            ("main.act", main),
            ("m/m.act", "open f;\n"),
            ("m/f.act", "open verb f() -> Int { return 1; }\nenum Secret { Hidden, }\n"),
        ],
    )
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

/// The diagnostics of `actus check` on `src/main.act`, which must fail.
fn check_stderr(root: &Path) -> String {
    let output = actus(root, &["check", "src/main.act"]);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success(), "the fixture must be rejected: {stderr}");
    stderr
}

const NOT_OPENED: &str =
    "`Fault` is exported by module `a`, which module `b` imports without `open`";

fn g_with_body(body: &str) -> String {
    format!("import {{ a }};\n{body}\nopen verb via_b() -> Int {{ return 0; }}\n")
}

/// REQ-MOD-0002, BUG-0179
#[test]
fn a_type_argument_of_a_constructor_is_reported_at_its_spelling() {
    let g = g_with_body("verb none() {\n    erg x = Option[Fault].None;\n    drop(x);\n}");
    let root = plain_import_project("constructor", &g);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/b/g.act: error[E1119] at 3:20:"), "{stderr}");
    assert!(stderr.contains(NOT_OPENED), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// REQ-MOD-0002, BUG-0179
#[test]
fn a_nested_type_argument_of_a_constructor_is_reported_at_its_spelling() {
    let g =
        g_with_body("verb ok() {\n    erg x = Result[Int, Option[Fault]].Ok(1);\n    drop(x);\n}");
    let root = plain_import_project("nested-constructor", &g);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/b/g.act: error[E1119] at 3:32:"), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// REQ-MOD-0002, BUG-0179
#[test]
fn a_nested_type_argument_of_a_declared_type_is_reported_at_its_spelling() {
    let g =
        g_with_body("verb ok() {\n    erg x: Result[Int, Option[Fault]] = Ok(1);\n    drop(x);\n}");
    let root = plain_import_project("declared-type", &g);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/b/g.act: error[E1119] at 3:31:"), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// REQ-MOD-0002, BUG-0179
#[test]
fn a_type_argument_of_a_generic_call_is_reported_at_its_spelling() {
    let g = g_with_body("verb pass[T]() {}\nverb call() {\n    pass[Option[Fault]]();\n}");
    let root = plain_import_project("generic-call", &g);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/b/g.act: error[E1119] at 4:17:"), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// REQ-MOD-0002, BUG-0179
#[test]
fn the_json_span_of_a_nested_type_argument_covers_only_its_name() {
    let g =
        g_with_body("verb ok() {\n    erg x = Result[Int, Option[Fault]].Ok(1);\n    drop(x);\n}");
    let root = plain_import_project("json", &g);
    let output = actus(&root, &["check", "--format", "json", "src/main.act"]);
    assert!(!output.status.success(), "the fixture must be rejected");
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
    let diagnostic = &report["diagnostics"][0];
    assert_eq!(diagnostic["code"], "E1119", "{report}");
    assert_eq!(diagnostic["start"], serde_json::json!({"line": 3, "column": 32}), "{report}");
    assert_eq!(diagnostic["end"], serde_json::json!({"line": 3, "column": 37}), "{report}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// BUG-0179
#[test]
fn an_unknown_type_argument_of_a_constructor_is_reported_at_its_spelling() {
    let main = "verb main() {\n    erg x = Option[Missing].None;\n    drop(x);\n}\n";
    let root = project("unknown", &[("main.act", main)]);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/main.act: error[E1023] at 2:20:"), "{stderr}");
    assert!(stderr.contains("unknown type `Missing`"), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// BUG-0179
#[test]
fn a_nested_unknown_type_argument_of_a_constructor_is_reported_at_its_spelling() {
    let main = "verb main() {\n    erg x = Result[Int, Option[Missing]].Err(Option[Int].None);\n    drop(x);\n}\n";
    let root = project("nested-unknown", &[("main.act", main)]);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/main.act: error[E1023] at 2:32:"), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// BUG-0179
#[test]
fn a_private_type_argument_of_a_declared_type_is_reported_at_its_spelling() {
    let main = "import m;\nverb main() {\n    erg x: Result[Int, Option[Secret]] = Ok(1);\n    drop(x);\n}\n";
    let root = private_type_project("private-declared", main);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/main.act: error[E1109] at 3:31:"), "{stderr}");
    assert!(stderr.contains("private declaration `Secret` from module `m`"), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// BUG-0179
#[test]
fn a_private_type_argument_of_a_cast_is_reported_at_its_spelling() {
    let main = "import m;\nverb main() {\n    erg x = 1 as Option[Secret];\n}\n";
    let root = private_type_project("private-cast", main);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/main.act: error[E1109] at 3:25:"), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// BUG-0179
#[test]
fn a_private_generic_argument_of_a_call_is_reported_at_its_spelling() {
    let main = "import m;\nverb pass[T]() {}\nverb main() {\n    pass[Secret]();\n}\n";
    let root = private_type_project("private-call", main);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/main.act: error[E1109] at 4:10:"), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// REQ-MOD-0002, BUG-0243
#[test]
fn a_type_argument_of_a_range_binding_is_reported_at_its_spelling() {
    let g = g_with_body("verb each() {\n    for erg i: Option[Fault] in 0 .. 3 {\n    }\n}");
    let root = plain_import_project("range-binding", &g);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/b/g.act: error[E1119] at 3:23:"), "{stderr}");
    assert!(stderr.contains(NOT_OPENED), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// REQ-MOD-0002, BUG-0243
#[test]
fn the_type_of_a_range_binding_is_reported_at_its_spelling() {
    let g = g_with_body("verb each() {\n    for erg i: Fault in 0 .. 3 {\n    }\n}");
    let root = plain_import_project("range-binding-type", &g);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/b/g.act: error[E1119] at 3:16:"), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// REQ-MOD-0002, BUG-0243
#[test]
fn a_nested_type_argument_of_an_array_binding_is_reported_at_its_spelling() {
    let g = g_with_body(
        "verb each(abs xs: Array[Int, 2]) {\n    for abs i: Result[Int, Option[Fault]] in xs {\n    }\n}",
    );
    let root = plain_import_project("array-binding", &g);
    let stderr = check_stderr(&root);
    assert!(stderr.contains("src/b/g.act: error[E1119] at 3:35:"), "{stderr}");
    fs::remove_dir_all(root).expect("remove fixture");
}

/// REQ-MOD-0020, BUG-0243
#[test]
fn a_private_type_argument_of_a_loop_binding_is_reported_at_its_spelling() {
    for (label, spelling) in [("unqualified", "Secret"), ("qualified", "m::Secret")] {
        let main = format!(
            "import m;\nverb main() {{\n    for erg i: Option[{spelling}] in 0 .. 3 {{\n    }}\n}}\n"
        );
        let root = private_type_project(&format!("private-binding-{label}"), &main);
        let stderr = check_stderr(&root);
        assert!(stderr.contains("src/main.act: error[E1109] at 3:23:"), "{label}: {stderr}");
        assert!(
            stderr.contains("private declaration `Secret` from module `m`"),
            "{label}: {stderr}"
        );
        fs::remove_dir_all(root).expect("remove fixture");
    }
}

/// The JSON span of a loop binding's type argument covers only its name.
/// REQ-MOD-0002, BUG-0243
#[test]
fn the_json_span_of_a_loop_binding_type_argument_covers_only_its_name() {
    let g = g_with_body("verb each() {\n    for erg i: Option[Fault] in 0 .. 3 {\n    }\n}");
    let root = plain_import_project("binding-json", &g);
    let output = actus(&root, &["check", "--format", "json", "src/main.act"]);
    assert!(!output.status.success(), "the fixture must be rejected");
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
    let diagnostic = &report["diagnostics"][0];
    assert_eq!(diagnostic["code"], "E1119", "{report}");
    assert_eq!(diagnostic["start"], serde_json::json!({"line": 3, "column": 23}), "{report}");
    assert_eq!(diagnostic["end"], serde_json::json!({"line": 3, "column": 28}), "{report}");
    fs::remove_dir_all(root).expect("remove fixture");
}
