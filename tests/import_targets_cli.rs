//! `actus check` on imports whose path or selection names nothing that can
//! take part (ADR-0110, 2026-12-08): the code, the message and the place in
//! the JSON report, for a path dependency, a module of the program and a
//! standard-library module.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

const LIBRARY_MANIFEST: &str =
    "[package]\nname = \"tools\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nkind = \"library\"\n";
const PROGRAM_MANIFEST: &str = "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[dependencies]\ntools = { path = \"../lib3\" }\n\n[build]\nruntime = \"std\"\n";
const VERBS: &str = "open verb one() -> Int { return 1; }\nopen verb two() -> Int { return 2; }\nopen verb three() -> Int { return 3; }\n";

/// A program `app` with the local module `local`, depending on the library
/// `tools` by path, with `main` as its root file and a fresh lockfile.
fn project(name: &str, main: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-import-targets-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    for (path, text) in [
        ("lib3/Actus.toml", LIBRARY_MANIFEST),
        ("lib3/src/lib.act", "open tools;\n"),
        ("lib3/src/tools/tools.act", "open verbs;\n"),
        ("lib3/src/tools/verbs.act", VERBS),
        ("app/Actus.toml", PROGRAM_MANIFEST),
        ("app/src/local/local.act", "open parts;\n"),
        ("app/src/local/parts.act", "open verb four() -> Int { return 4; }\n"),
        ("app/src/main.act", main),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write fixture file");
    }
    let lock = actus(&root.join("app"), &["lock"]);
    assert!(lock.status.success(), "{}", String::from_utf8_lossy(&lock.stderr));
    root
}

fn actus(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(directory)
        .output()
        .expect("run actus")
}

/// The one diagnostic of `actus check --format json` on `main`, as
/// (code, message, line, column).
fn diagnostic(name: &str, main: &str) -> (String, String, u64, u64) {
    let root = project(name, main);
    let output = actus(&root.join("app"), &["check", "--format", "json"]);
    let document: Value = serde_json::from_slice(&output.stdout).expect("one JSON document");
    let _ = fs::remove_dir_all(&root);
    assert_eq!(output.status.code(), Some(1), "{document}");
    let entries = document["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(entries.len(), 1, "{document}");
    let entry = &entries[0];
    let field = |key: &str| entry["start"][key].as_u64().expect("position");
    (
        entry["code"].as_str().expect("code").to_owned(),
        entry["message"].as_str().expect("message").to_owned(),
        field("line"),
        field("column"),
    )
}

const MAIN_BODY: &str = "\nverb main() {\n}\n";

/// REQ-MOD-0015
#[test]
fn a_path_through_a_verb_of_a_dependency_is_e1158_at_the_import() {
    let (code, message, line, column) =
        diagnostic("verb", &format!("import tools::one;{MAIN_BODY}"));
    assert_eq!((code.as_str(), line, column), ("E1158", 1, 1), "{message}");
    assert_eq!(
        message,
        "`one` is a verb that `tools` exports, not a module: an import path names only modules; \
         select it with `import { tools { one } };` or call `tools::one`"
    );
}

/// REQ-MOD-0015
#[test]
fn a_path_through_a_file_of_a_module_is_e1158() {
    let (code, message, ..) = diagnostic("file", &format!("import local::parts;{MAIN_BODY}"));
    assert_eq!(code, "E1158", "{message}");
    assert_eq!(
        message,
        "`parts` is a file of module `local`, not a module: its declarations belong to `local`; \
         import `local`"
    );
}

/// REQ-MOD-0016
#[test]
fn a_path_through_nothing_in_a_dependency_is_e1100() {
    let (code, message, line, _) =
        diagnostic("nothing", &format!("import tools::nothing;{MAIN_BODY}"));
    assert_eq!((code.as_str(), line), ("E1100", 1), "{message}");
    assert_eq!(message, "module `tools` has no child module or declaration `nothing`");
}

/// REQ-MOD-0018, BUG-0214
#[test]
fn a_selection_of_a_name_the_dependency_does_not_export_is_e1159() {
    let (code, message, line, column) =
        diagnostic("missing", &format!("import {{ tools {{ onne }} }};{MAIN_BODY}"));
    assert_eq!((code.as_str(), line, column), ("E1159", 1, 10), "{message}");
    assert_eq!(message, "`tools` exports no declaration `onne`; did you mean `one`?");
}

/// REQ-MOD-0018, BUG-0214
#[test]
fn a_selection_from_a_standard_library_module_is_checked() {
    for (name, import) in [
        ("std", "import { std::io { nothing } };"),
        ("std-open", "import { open std::io { nothing } };"),
    ] {
        let (code, message, ..) = diagnostic(name, &format!("{import}{MAIN_BODY}"));
        assert_eq!(code, "E1159", "{import}: {message}");
        assert_eq!(message, "`std::io` exports no declaration `nothing`");
    }
}

/// REQ-MOD-0019, BUG-0214
#[test]
fn a_name_selected_twice_from_a_dependency_is_e1159() {
    let (code, message, ..) =
        diagnostic("twice", &format!("import {{ tools {{ one, one }} }};{MAIN_BODY}"));
    assert_eq!(code, "E1159", "{message}");
    assert_eq!(message, "`one` is selected twice from `tools`");
}

/// REQ-MOD-0018
#[test]
fn selections_of_exported_names_and_plain_imports_still_check() {
    let main = "import { tools { one } };\nimport { local { four } };\nimport std::io;\n\nverb main() -> Int {\n    return one() + four();\n}\n";
    let root = project("accepted", main);
    let output = actus(&root.join("app"), &["check"]);
    let _ = fs::remove_dir_all(&root);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
