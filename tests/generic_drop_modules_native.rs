//! A generic verb of another module that takes a `dat T` releases it at its
//! end (REQ-CLEAN-0012). When `T` is a type of the root with a drop contract,
//! the specialization in that module runs the contract the root defines, once
//! (REQ-CLEAN-0066); it named a cleanup symbol of its own module that no object
//! defines, and the build stopped on both back ends (BUG-0261). Each program
//! runs on every back end that is built in, under valgrind when it is
//! installed.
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

/// A `Node` with a drop contract that prints its value, and a `Pair` that owns
/// a `Node` and a `Buffer`.
const ROOT_TYPES: &str = "import { lib };\n\n\
    struct Node {\n    erg value: Int,\n}\n\n\
    perform Drop for Node {\n    verb drop(ins self: Node) {\n        println(int: self.value);\n    }\n}\n\n\
    struct Pair {\n    erg node: Node,\n    erg bytes: Buffer,\n}\n\n";

/// A number no other call in this test process has used, so tests that run in
/// parallel never share a temporary directory.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// A project with the module `lib` and `main` as its root.
fn project(label: &str, main: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-generic-drop-{label}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    for (path, content) in [
        ("Actus.toml", MANIFEST),
        ("src/main.act", main),
        ("src/lib/lib.act", LIB_FACADE),
        ("src/lib/release.act", LIB_RELEASE),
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

/// BUG-0261, REQ-CLEAN-0012, REQ-CLEAN-0066
#[test]
fn a_generic_verb_of_another_module_runs_the_drop_contract_of_a_root_type_once() {
    let main = format!(
        "{ROOT_TYPES}verb main() -> Int {{\n    lib::consume[Node](x: dat Node {{ value: 7 }});\n    \
         return 0;\n}}\n"
    );
    assert_runs("node", &main, "7\n");
}

/// BUG-0261, REQ-CLEAN-0012, REQ-CLEAN-0066
#[test]
fn a_generic_verb_of_another_module_releases_a_root_type_that_owns_a_contract() {
    let main = format!(
        "{ROOT_TYPES}verb main() -> Int {{\n    lib::consume[Int](x: dat 3);\n    \
         lib::consume[Pair](x: dat Pair {{ node: Node {{ value: 8 }}, bytes: Buffer[4] }});\n    \
         erg kept = Node {{ value: 9 }};\n    return 0;\n}}\n"
    );
    assert_runs("pair", &main, "8\n9\n");
}
