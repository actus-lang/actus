//! Bug #187: two modules that declare an identical verb were merged by the
//! validation, but the two verbs have two native symbols, so `check --strict`
//! passed and the link failed with `undefined reference`. Until ADR-0141
//! gives each call the provider it names, an identical verb of another module
//! is `E1110` like a different one (REQ-MOD-0006). Identical `extern "C"`
//! declarations are one C symbol and stay accepted, and so do identical
//! constants (inlined, no symbol).

#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str =
    "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const SIZE_VERB: &str =
    "\"\"\"Size of one frame header in bytes.\"\"\"\nopen verb size() -> Int {\n    return 8;\n}\n";
const BRIDGE: &str = "\"\"\"Reads the C clock through an abs buffer.\"\"\"\nopen unsafe extern \"C\" verb shared_bridge(abs buffer: Buffer) -> Int;\n";

fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Two modules `left` and `right` that each declare `item` with `body`, and
/// the given `main.act`.
fn project(item: &str, body: &str, main: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-identical-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let mut files = vec![("Actus.toml".to_owned(), MANIFEST.to_owned())];
    files.push(("src/main.act".to_owned(), main.to_owned()));
    for module in ["left", "right"] {
        let facade = format!("\"\"\"Facade of the {module} module.\"\"\"\nopen {item};\n");
        files.push((format!("src/{module}/{module}.act"), facade));
        files.push((format!("src/{module}/{item}.act"), body.to_owned()));
    }
    for (path, content) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

fn check_strict(root: &PathBuf) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", "--strict"])
        .current_dir(root)
        .output()
        .expect("run actus check");
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

fn assert_collision(main: &str) {
    let root = project("size", SIZE_VERB, main);
    let (success, stderr) = check_strict(&root);
    assert!(!success, "identical verbs of two modules must not check: {stderr}");
    assert!(stderr.contains("error[E1110]"), "{stderr}");
    assert!(stderr.contains("verb `size`"), "{stderr}");
    assert!(stderr.contains("`left` and `right`"), "{stderr}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0006, BUG-0187
#[test]
fn identical_verbs_called_through_both_modules_are_e1110() {
    assert_collision(
        "import left;\nimport right;\n\n\"\"\"Calls both.\"\"\"\nverb main() -> Int {\n    return left::size() + right::size();\n}\n",
    );
}

/// REQ-MOD-0006, BUG-0187
#[test]
fn identical_verbs_with_one_module_called_are_e1110() {
    assert_collision(
        "import left;\nimport right;\n\n\"\"\"Calls one.\"\"\"\nverb main() -> Int {\n    return left::size();\n}\n",
    );
}

/// REQ-MOD-0006, BUG-0187
#[test]
fn identical_verbs_opened_and_called_unqualified_are_e1110() {
    assert_collision(
        "import { open left, open right };\n\n\"\"\"Calls size.\"\"\"\nverb main() -> Int {\n    return size();\n}\n",
    );
}

/// REQ-MOD-0006
#[test]
fn identical_extern_declarations_stay_one_symbol() {
    let main = "import left;\nimport right;\n\n\"\"\"Entry.\"\"\"\nverb main() -> Int {\n    return 0;\n}\n";
    let root = project("bridge", BRIDGE, main);
    let (success, stderr) = check_strict(&root);
    assert!(success, "identical extern declarations must be accepted: {stderr}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0006
#[test]
fn identical_constants_of_two_modules_stay_accepted() {
    let body = "\"\"\"Frame limit written identically in two modules.\"\"\"\nopen const LIMIT: Int = 10;\n";
    let main = "import left;\nimport right;\n\n\"\"\"Adds both.\"\"\"\nverb main() -> Int {\n    return left::LIMIT + right::LIMIT;\n}\n";
    let root = project("limit", body, main);
    let (success, stderr) = check_strict(&root);
    assert!(success, "identical constants must stay accepted: {stderr}");
    let _ = fs::remove_dir_all(root);
}
