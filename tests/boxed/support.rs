//! Projects that use `std::boxed`, built on every back end that is built in
//! and run under valgrind when it is installed.
#![allow(dead_code)]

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

/// The back ends built into this test run.
pub fn backends() -> Vec<&'static str> {
    [LLVM, CRANELIFT].into_iter().flatten().collect()
}

const MANIFEST: &str = "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n\
    entry = \"main\"\n\n[build]\nruntime = \"std\"\n";

/// A `Page` of more than 70 000 bytes that owns a `Node`, whose drop contract
/// prints its number, and a `Buffer`; and verbs that take part with it.
pub const PAGE: &str = r#"
struct Node { erg id: Int, }

perform Drop for Node {
    verb drop(ins self: Node) { println(int: self.id); }
}

struct Page {
    bytes: Array[u8, 70000],
    erg first: Node,
    count: Int,
    erg title: Buffer,
    erg last: Node,
}

meta effect("allocation")
verb make(erg count: Int) -> Result[Boxed[Page], BoxedError] {
    erg title = Buffer[3];
    return box(value: dat Page {
        bytes: Array[u8, 70000](),
        first: Node { id: count + 1, },
        count: count,
        title: title,
        last: Node { id: count + 2, },
    });
}

verb fill(ins page: Page) {
    page.bytes[69999] = 7;
    page.count += 1;
}

verb look(abs page: Page) -> Int {
    return page.count + (page.bytes[69999] as Int);
}

verb end(dat page: Boxed[Page]) -> Int {
    return page.count;
}
"#;

/// The entry point: it prints `failed` when `run` has no block.
pub const MAIN: &str = r#"
meta effect("allocation")
verb main() -> Int {
    erg result = run();
    return case dat result { Result.Ok(code) => code, Result.Err(_) => 98, };
}
"#;

/// A number no other call in this test process has used, so tests that run in
/// parallel never share a temporary directory.
pub fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// A project of the source files `files`.
pub fn project(label: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-boxed-{label}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    for (path, content) in files.iter().chain(&[("Actus.toml", MANIFEST)]) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    actus::configuration::ActusLock::sync(&root.join("Actus.toml")).expect("write Actus.lock");
    root
}

pub fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// Runs `binary`, under valgrind when it is installed, which exits with 99 on
/// a definite leak or an invalid access.
pub fn execute(binary: &Path) -> Output {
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

/// Builds the project of `files` on `backend` and gives its executable.
pub fn build(label: &str, backend: &str, files: &[(&str, &str)]) -> (PathBuf, PathBuf) {
    build_in(project(&format!("{label}-{backend}"), files), label, backend)
}

/// Builds the project in `root` on `backend` and gives its executable.
fn build_in(root: PathBuf, label: &str, backend: &str) -> (PathBuf, PathBuf) {
    let binary = root.join("program.bin");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .current_dir(&root)
        .output()
        .expect("start the build");
    let errors = String::from_utf8_lossy(&build.stderr).into_owned();
    assert!(build.status.success(), "{label} on {backend}: {errors}");
    (root, binary)
}

/// Builds the project of `files` on every back end that is built in, runs it
/// and checks that it prints `expected`, its lines joined by spaces, and exits
/// with 0.
pub fn assert_project_runs(label: &str, files: &[(&str, &str)], expected: &str) {
    assert_runs(label, expected, |backend| build(label, backend, files));
}

/// [`assert_project_runs`] of a project linked with the C file `{library}.c` of `files`.
pub fn assert_project_runs_with(
    label: &str,
    files: &[(&str, &str)],
    library: &str,
    expected: &str,
) {
    assert_runs(label, expected, |backend| {
        let root = project(&format!("{label}-{backend}"), files);
        let in_root = |command: &mut Command| {
            let status = command.current_dir(&root).status().expect("start a C tool");
            assert!(status.success(), "{command:?}");
        };
        let (source, object) = (format!("{library}.c"), format!("{library}.o"));
        in_root(Command::new("cc").args(["-c", &source, "-o", &object]));
        in_root(Command::new("ar").args(["crs", &format!("lib{library}.a"), &object]));
        let manifest = format!(
            "{MANIFEST}library_paths = [\".\"]\n\n[[build.libraries]]\nname = \"{library}\"\n\
             kind = \"static\"\n"
        );
        fs::write(root.join("Actus.toml"), manifest).expect("write Actus.toml");
        let lock = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
        lock.expect("write Actus.lock");
        build_in(root, label, backend)
    });
}

/// Runs what `build` makes on every back end, under valgrind, and checks what
/// it prints.
fn assert_runs(label: &str, expected: &str, build: impl Fn(&str) -> (PathBuf, PathBuf)) {
    let mut ran = 0;
    for backend in backends() {
        let (root, binary) = build(backend);
        let output = execute(&binary);
        let _ = fs::remove_dir_all(&root);
        let printed = String::from_utf8_lossy(&output.stdout).lines().collect::<Vec<_>>().join(" ");
        assert_eq!(printed, expected, "{label} on {backend}");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{label} on {backend}: {errors}");
        ran += 1;
    }
    assert!(ran > 0, "no back end ran");
}

/// Runs `source` after the import of `std::boxed`, and `PAGE` and `MAIN`
/// around it.
pub fn assert_page_runs(label: &str, source: &str, expected: &str) {
    let main = format!("import {{ open std::boxed, }};\n{PAGE}{source}{MAIN}");
    assert_project_runs(label, &[("src/main.act", &main)], expected);
}

/// A program whose verb `run` does `body`.
pub fn assert_run_prints(label: &str, body: &str, expected: &str) {
    let run = format!(
        "meta effect(\"allocation\")\nverb run() -> Result[Int, BoxedError] {{\n{body}\n    \
         return Ok(0);\n}}\n"
    );
    assert_page_runs(label, &run, expected);
}

/// What `actus check` prints about the project of `files`, which it rejects.
pub fn check_errors(label: &str, files: &[(&str, &str)]) -> String {
    let root = project(label, files);
    let check = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .current_dir(&root)
        .output()
        .expect("start the check");
    let _ = fs::remove_dir_all(&root);
    let errors = String::from_utf8_lossy(&check.stderr).into_owned();
    assert!(!check.status.success(), "{label} is accepted: {errors}");
    errors
}
