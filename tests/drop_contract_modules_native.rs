//! A drop contract is the last action of every owner of its type. It runs
//! wherever an owner of the type ends, in the module that declares it or in an
//! importer, whether or not its `perform` is `open`: `open` decides only what an
//! importer can name (REQ-CLEAN-0087). An importer's owner of a type whose
//! contract was performed without `open` was released without the contract,
//! silently (BUG-0266). Each program runs on every back end that is built in,
//! under valgrind when it is installed.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
#[cfg(feature = "cranelift")]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(feature = "cranelift"))]
const CRANELIFT: Option<&str> = None;

const MANIFEST: &str =
    "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

const LIB_FACADE: &str = "\"\"\"Facade.\"\"\"\nopen release;\n";

const LIB_RELEASE: &str = "\"\"\"Takes the value and releases it at its end.\"\"\"\nopen verb consume[T](dat x: T) {\n}\n";

const TYPES_FACADE: &str = "\"\"\"Facade.\"\"\"\nopen node;\n";

/// An open `Node` whose drop contract is performed without `open`, and an open
/// `Holder` that owns a `Node`.
const TYPES_NODE: &str = "open struct Node {\n    erg value: Int,\n}\n\n\
    perform Drop for Node {\n    verb drop(ins self: Node) {\n        println(int: self.value);\n    }\n}\n\n\
    open struct Holder {\n    erg node: Node,\n}\n\n\
    open verb holder() -> Holder {\n    return Holder { node: Node { value: 3 } };\n}\n\n\
    open verb local() {\n    erg node = Node { value: 1 };\n}\n";

/// A number no other call in this test process has used, so tests that run in
/// parallel never share a temporary directory.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// A project with the module `lib`, the module `types` and `main` as its root.
fn project(label: &str, main: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-drop-modules-{label}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    for (path, content) in [
        ("Actus.toml", MANIFEST),
        ("src/main.act", main),
        ("src/lib/lib.act", LIB_FACADE),
        ("src/lib/release.act", LIB_RELEASE),
        ("src/types/types.act", TYPES_FACADE),
        ("src/types/node.act", TYPES_NODE),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// Runs `binary`, under valgrind when it is installed, which exits with 99 on
/// a definite leak or an invalid access.
fn execute(binary: &Path) -> Output {
    if !valgrind_installed() {
        eprintln!("valgrind is not installed: the program runs without the leak check");
        return Command::new(binary).output().expect("run the program");
    }
    Command::new("valgrind")
        .args(["--error-exitcode=99", "--leak-check=full", "--errors-for-leak-kinds=definite"])
        .arg(binary)
        .output()
        .expect("start valgrind")
}

/// Builds the project on every back end that is built in, runs it and checks
/// that it prints `expected` and exits with 0.
fn assert_runs(label: &str, main: &str, expected: &str) {
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = project(&format!("{label}-{backend}"), main);
        let binary = root.join("program.bin");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", "--backend", backend, "--emit", "exe", "-o"])
            .arg(&binary)
            .current_dir(&root)
            .output()
            .expect("start the build");
        assert!(
            build.status.success(),
            "{label} on {backend}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let output = execute(&binary);
        let _ = fs::remove_dir_all(&root);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{label} on {backend}");
        assert_eq!(
            output.status.code(),
            Some(0),
            "{label} on {backend}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        ran += 1;
    }
    assert!(ran > 0, "no back end ran");
}

/// BUG-0266, REQ-CLEAN-0087
#[test]
fn an_owner_in_the_importer_runs_a_drop_contract_performed_without_open() {
    let main = "import { types };\n\nverb main() -> Int {\n    types::local();\n    \
                erg node = types::Node { value: 2 };\n    return 0;\n}\n";
    assert_runs("root", main, "1\n2\n");
}

/// BUG-0266, REQ-CLEAN-0087
#[test]
fn a_field_of_an_importer_owner_runs_a_drop_contract_performed_without_open() {
    let main = "import { types };\n\nverb main() -> Int {\n    \
                erg holder = types::holder();\n    return 0;\n}\n";
    assert_runs("field", main, "3\n");
}

/// BUG-0266, REQ-CLEAN-0087
#[test]
fn a_generic_verb_of_a_third_module_runs_a_drop_contract_performed_without_open() {
    let main = "import { lib, types };\n\nverb main() -> Int {\n    \
                lib::consume[types::Node](x: dat types::Node { value: 4 });\n    return 0;\n}\n";
    assert_runs("third", main, "4\n");
}

/// BUG-0266, REQ-CLEAN-0087
#[test]
fn a_selected_type_brings_its_drop_contract_performed_without_open() {
    let main = "import { types { Node } };\n\nverb main() -> Int {\n    \
                erg node = Node { value: 5 };\n    return 0;\n}\n";
    assert_runs("selected", main, "5\n");
}
