//! Bug #141: checking one module file on its own loads the module once as the
//! module under check and once more as the parent facade of a child module
//! that a sibling imports. Both are one module, so its private verbs must not
//! collide with themselves (E1110). Two different modules that declare one
//! struct name still collide; two verbs of one name never do (REQ-MOD-0008).

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str =
    "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-module-file-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let base = [("Actus.toml", MANIFEST), ("src/main.act", "import shapes;\n\nverb main() {\n}\n")];
    for (path, content) in base.iter().chain(files) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

/// A module whose sibling `use_extra` imports its child module `extra` and
/// declares the private verb `helper`.
fn shapes_with_child_import(name: &str) -> PathBuf {
    project(
        name,
        &[
            ("src/shapes/shapes.act", "open area;\nopen use_extra;\nopen extra;\n"),
            ("src/shapes/area.act", "open verb area() -> Int {\n    return 1;\n}\n"),
            (
                "src/shapes/use_extra.act",
                "import {\n    shapes::extra,\n};\n\nverb helper() -> Int {\n    return extra::one();\n}\n",
            ),
            ("src/shapes/extra/extra.act", "open one;\n"),
            ("src/shapes/extra/one.act", "open verb one() -> Int {\n    return 1;\n}\n"),
        ],
    )
}

fn run(root: &Path, arguments: &[&str]) -> (bool, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).replace('\\', "/"),
    )
}

fn assert_file_checks(root: &Path, file: &str) {
    let (success, stdout, stderr) = run(root, &["check", file]);
    assert!(success, "{file}: {stdout}{stderr}");
    assert!(!stderr.contains("E1110"), "{file}: {stderr}");
}

#[test]
fn the_project_checks_from_its_entry() {
    let root = shapes_with_child_import("entry");
    let (success, stdout, stderr) = run(&root, &["check"]);
    assert!(success, "{stdout}{stderr}");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn every_file_of_a_module_with_a_child_import_checks_on_its_own() {
    let root = shapes_with_child_import("every-file");
    for file in ["src/shapes/area.act", "src/shapes/use_extra.act", "src/shapes/shapes.act"] {
        assert_file_checks(&root, file);
    }
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn a_file_of_the_child_module_checks_on_its_own() {
    let root = shapes_with_child_import("child-file");
    assert_file_checks(&root, "src/shapes/extra/one.act");
    assert_file_checks(&root, "src/shapes/extra/extra.act");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn a_module_file_sees_the_names_a_sibling_imports() {
    let root = project(
        "sibling-import",
        &[
            ("src/shapes/shapes.act", "open area;\nopen use_extra;\nopen extra;\n"),
            ("src/shapes/area.act", "open verb area() -> Int {\n    return ping();\n}\n"),
            (
                "src/shapes/use_extra.act",
                "import {\n    open other,\n    shapes::extra,\n};\n\nverb helper() -> Int {\n    return extra::one();\n}\n",
            ),
            ("src/shapes/extra/extra.act", "open one;\n"),
            ("src/shapes/extra/one.act", "open verb one() -> Int {\n    return 1;\n}\n"),
            ("src/other/other.act", "open api;\n"),
            ("src/other/api.act", "open verb ping() -> Int {\n    return 7;\n}\n"),
        ],
    );
    let (entry_success, entry_stdout, entry_stderr) = run(&root, &["check"]);
    assert!(entry_success, "{entry_stdout}{entry_stderr}");
    assert_file_checks(&root, "src/shapes/area.act");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn the_json_check_of_a_module_file_has_no_diagnostics() {
    let root = shapes_with_child_import("json");
    let (success, stdout, stderr) =
        run(&root, &["check", "--format", "json", "src/shapes/area.act"]);
    assert!(success, "{stdout}{stderr}");
    let report: serde_json::Value = serde_json::from_str(&stdout).expect("json report");
    assert_eq!(report["success"], true, "{stdout}");
    assert_eq!(report["diagnostics"].as_array().map(Vec::len), Some(0), "{stdout}");
    fs::remove_dir_all(&root).expect("remove the project");
}

/// REQ-MOD-0008
#[test]
fn two_modules_declaring_one_verb_name_do_not_collide_in_a_module_file() {
    let root = project(
        "verb-coexist",
        &[
            ("src/shapes/shapes.act", "open area;\n"),
            (
                "src/shapes/area.act",
                "import other;\n\nopen verb area() -> Int {\n    return 1;\n}\n\nverb shared() -> Int {\n    return 1;\n}\n",
            ),
            ("src/other/other.act", "open api;\n"),
            ("src/other/api.act", "open verb shared() -> Int {\n    return 2;\n}\n"),
        ],
    );
    let (success, stdout, stderr) = run(&root, &["check", "src/shapes/area.act"]);
    assert!(success, "{stdout}{stderr}");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn two_different_modules_declaring_one_struct_name_still_collide_in_a_module_file() {
    let root = project(
        "real-collision",
        &[
            ("src/shapes/shapes.act", "open area;\n"),
            (
                "src/shapes/area.act",
                "import other;\n\nopen verb area() -> Int {\n    return 1;\n}\n\nstruct Shared {\n    side: Int,\n}\n",
            ),
            ("src/other/other.act", "open api;\n"),
            ("src/other/api.act", "open struct Shared {\n    side: Int,\n    corners: Int,\n}\n"),
        ],
    );
    let (success, stdout, stderr) = run(&root, &["check", "src/shapes/area.act"]);
    assert!(!success, "{stdout}{stderr}");
    assert!(stderr.contains("error[E1110]"), "{stderr}");
    assert!(stderr.contains("struct `Shared` would collide between modules"), "{stderr}");
    fs::remove_dir_all(&root).expect("remove the project");
}
