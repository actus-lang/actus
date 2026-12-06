//! Bug #187: two modules that declare an identical verb were merged by the
//! validation, but the two verbs have two native symbols, so `check --strict`
//! passed and the link failed with `undefined reference`. A verb of a module is
//! its own declaration with its own symbol, and a call names the one it
//! resolves to (REQ-MOD-0008): both verbs build and run, and an unqualified
//! name that both can answer is `E1155`. Identical `extern "C"` declarations
//! are one C symbol and stay accepted (REQ-MOD-0009). Identical constants are
//! two constants (REQ-MOD-0010).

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

/// The backends this build can run.
fn backends() -> Vec<&'static str> {
    let mut backends = Vec::new();
    if cfg!(feature = "llvm") {
        backends.push("llvm");
    }
    if cfg!(feature = "cranelift") {
        backends.push("cranelift");
    }
    backends
}

/// Builds and runs `main` on every backend and returns the exit status.
fn run_on_every_backend(main: &str) -> i32 {
    run_project_on_every_backend(project("size", SIZE_VERB, main))
}

fn run_project_on_every_backend(root: PathBuf) -> i32 {
    let (success, stderr) = check_strict(&root);
    assert!(success, "verbs of two modules must check: {stderr}");
    let mut statuses = Vec::new();
    for backend in backends() {
        let output = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["run", "--backend", backend])
            .current_dir(&root)
            .output()
            .expect("run actus run");
        assert!(
            !String::from_utf8_lossy(&output.stderr).contains("undefined reference"),
            "{backend}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        statuses.push(output.status.code().expect("the program exits"));
    }
    let _ = fs::remove_dir_all(root);
    assert!(statuses.windows(2).all(|pair| pair[0] == pair[1]), "backends disagree: {statuses:?}");
    statuses[0]
}

/// REQ-MOD-0008, BUG-0187
#[test]
fn identical_verbs_called_through_both_modules_build_and_run() {
    let status = run_on_every_backend(
        "import left;\nimport right;\n\n\"\"\"Calls both.\"\"\"\nverb main() -> Int {\n    return left::size() + right::size();\n}\n",
    );
    assert_eq!(status, 16);
}

/// REQ-MOD-0008
#[test]
fn different_verbs_of_one_name_run_each_by_its_qualifier() {
    let main = "import left;\nimport right;\n\n\"\"\"Calls both.\"\"\"\nverb main() -> Int {\n    return left::size() + right::size();\n}\n";
    let root = project("size", SIZE_VERB, main);
    let other = SIZE_VERB.replace("return 8;", "return 20;");
    fs::write(root.join("src/right/size.act"), other).expect("write the right module");
    assert_eq!(run_project_on_every_backend(root), 28);
}

/// REQ-MOD-0008, BUG-0187
#[test]
fn identical_verbs_with_one_module_called_build_and_run() {
    let status = run_on_every_backend(
        "import left;\nimport right;\n\n\"\"\"Calls one.\"\"\"\nverb main() -> Int {\n    return left::size();\n}\n",
    );
    assert_eq!(status, 8);
}

/// REQ-MOD-0007, REQ-MOD-0008, BUG-0187
#[test]
fn identical_verbs_opened_and_called_unqualified_are_ambiguous() {
    let main = "import { open left, open right };\n\n\"\"\"Calls size.\"\"\"\nverb main() -> Int {\n    return size();\n}\n";
    let root = project("size", SIZE_VERB, main);
    let (success, stderr) = check_strict(&root);
    assert!(!success, "an unqualified name that two verbs answer must not check: {stderr}");
    assert!(stderr.contains("error[E1155]"), "{stderr}");
    assert!(stderr.contains("`left::size` or `right::size`"), "{stderr}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0009
#[test]
fn identical_extern_declarations_stay_one_symbol() {
    let main = "import left;\nimport right;\n\n\"\"\"Entry.\"\"\"\nverb main() -> Int {\n    return 0;\n}\n";
    let root = project("bridge", BRIDGE, main);
    let (success, stderr) = check_strict(&root);
    assert!(success, "identical extern declarations must be accepted: {stderr}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0010, BUG-0187
#[test]
fn identical_constants_of_two_modules_stay_accepted() {
    let body = "\"\"\"Frame limit written identically in two modules.\"\"\"\nopen const LIMIT: Int = 10;\n";
    let main = "import left;\nimport right;\n\n\"\"\"Adds both.\"\"\"\nverb main() -> Int {\n    return left::LIMIT + right::LIMIT;\n}\n";
    let root = project("limit", body, main);
    let (success, stderr) = check_strict(&root);
    assert!(success, "identical constants must stay accepted: {stderr}");
    let _ = fs::remove_dir_all(root);
}

const OWN_VERB: &str =
    "\"\"\"Makes three, in the program.\"\"\"\nverb make(abs n: Int) -> Int {\n    return 3;\n}\n";
const LEFT_MAKE_SEVEN: &str = "\"\"\"Makes seven, in the module.\"\"\"\nopen verb make(abs n: Int) -> Int {\n    return 7;\n}\n";
const LEFT_MAKE_HEADER: &str = "\"\"\"A header of the module.\"\"\"\nopen struct Header {\n    \"\"\"Length of the header.\"\"\"\n    length: Int,\n}\n\n\"\"\"Makes a header, in the module.\"\"\"\nopen verb make(abs n: Int) -> Header {\n    return Header { length: n };\n}\n";

/// A program whose `main.act` declares `make` and imports a module `left` that
/// declares `make` too, with `body` as the module and `entry` as the verb `main`.
fn own_verb_project(body: &str, import: &str, entry: &str) -> PathBuf {
    let main =
        format!("{import}\n\n{OWN_VERB}\n\"\"\"Entry.\"\"\"\nverb main() -> Int {{\n{entry}\n}}\n");
    let root = project("body", body, &main);
    fs::remove_dir_all(root.join("src/right")).expect("remove the unused module");
    root
}

/// REQ-MOD-0008, BUG-0195
///
/// A plain import opens nothing (ADR-0110): the unqualified `make` names the
/// verb the program declares, not the verb of the imported module.
#[test]
fn unqualified_name_is_the_own_verb_not_the_one_of_a_plain_import() {
    let root = own_verb_project(LEFT_MAKE_SEVEN, "import left;", "    return make(n: abs 1);");
    assert_eq!(run_project_on_every_backend(root), 3);
}

/// REQ-MOD-0008, BUG-0195
///
/// The same when the two verbs differ in their signature: the program checks
/// and the own verb is called.
#[test]
fn own_verb_with_another_signature_is_called_over_a_plain_import() {
    let root = own_verb_project(LEFT_MAKE_HEADER, "import left;", "    return make(n: abs 1);");
    assert_eq!(run_project_on_every_backend(root), 3);
}

/// REQ-MOD-0008, BUG-0195
///
/// The qualified name still names the verb of the module.
#[test]
fn qualified_call_reaches_the_module_verb_beside_an_own_verb() {
    let entry = "    return left::make(n: abs 1) + make(n: abs 1);";
    let root = own_verb_project(LEFT_MAKE_SEVEN, "import left;", entry);
    assert_eq!(run_project_on_every_backend(root), 10);
}

/// REQ-MOD-0007, BUG-0195
///
/// An import that opens the module offers its `make` beside the own one: the
/// unqualified name is ambiguous.
#[test]
fn unqualified_name_is_ambiguous_with_an_opened_import_and_an_own_verb() {
    let root =
        own_verb_project(LEFT_MAKE_SEVEN, "import { open left };", "    return make(n: abs 1);");
    let (success, stderr) = check_strict(&root);
    assert!(!success, "{stderr}");
    assert!(stderr.contains("error[E1155]"), "{stderr}");
    let _ = fs::remove_dir_all(root);
}
