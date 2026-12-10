//! A payload that a `case dat` arm discards with `_` is released by the drop
//! contract of its type, however the type is written (REQ-CLEAN-0001, BUG-0190):
//! `Result[m::Token, Int]` and `Result[Token, Int]` name one type. The release is
//! seen in the output of a `Drop` role, and for a standard-library `File` in the
//! open file descriptors that valgrind reports, when valgrind is installed.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str = "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\n";

const MODULE: &str = "\"\"\"Token with a drop contract.\"\"\"\n\
open struct Token {\n    \"\"\"Value.\"\"\"\n    value: Int,\n}\n\n\
\"\"\"Drop prints the value.\"\"\"\n\
open perform Drop for Token {\n    \"\"\"Prints the value.\"\"\"\n    verb drop(ins self: Token) {\n        println(int: self.value);\n    }\n}\n\n\
\"\"\"Builds a result holding a token.\"\"\"\n\
open verb make(dat n: Int) -> Result[Token, Int] {\n    return Result[Token, Int].Ok(Token { value: n });\n}\n";

fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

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

fn project(files: &[(&str, String)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-qualified-drop-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create the project");
    fs::write(root.join("Actus.toml"), MANIFEST).expect("write the manifest");
    for (path, content) in files {
        let path = root.join("src").join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    let lock = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("lock")
        .current_dir(&root)
        .output()
        .expect("lock");
    assert!(lock.status.success(), "{}", String::from_utf8_lossy(&lock.stderr));
    root
}

/// Builds the project on `backend` and returns the binary.
fn build(root: &Path, backend: &str) -> PathBuf {
    let binary = root.join(format!("prog-{backend}"));
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .current_dir(root)
        .output()
        .expect("build");
    assert!(output.status.success(), "{backend}: {}", String::from_utf8_lossy(&output.stderr));
    binary
}

fn main_source(import_line: &str, ty: &str, call: &str) -> String {
    format!(
        "{import_line}\n\n\"\"\"Discards the payload with a wildcard arm.\"\"\"\nverb main() -> Int {{\n    \
         println(int: 1);\n    erg result: Result[{ty}, Int] = {call}(n: dat 7);\n    \
         erg status = case dat result {{\n        Result.Ok(_) => 0,\n        Result.Err(_) => 1,\n    }};\n    \
         println(int: 2);\n    return status;\n}}\n"
    )
}

/// REQ-CLEAN-0001, BUG-0190
#[test]
fn a_discarded_payload_runs_its_drop_whether_or_not_its_type_is_qualified() {
    for (import_line, ty, call) in [
        ("import { open m };", "Token", "make"),
        ("import m;", "m::Token", "m::make"),
        ("import { open m };", "m::Token", "make"),
    ] {
        let files = [
            ("main.act", main_source(import_line, ty, call)),
            ("m/m.act", "\"\"\"Facade.\"\"\"\nopen body;\n".to_owned()),
            ("m/body.act", MODULE.to_owned()),
        ];
        let root = project(&files);
        for backend in backends() {
            let output = Command::new(build(&root, backend)).output().expect("run");
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                "1\n7\n2\n",
                "`{ty}` on {backend}: the drop contract did not run"
            );
        }
        let _ = fs::remove_dir_all(root);
    }
}

/// The `N open (M inherited)` counts of valgrind's `--track-fds` summary.
fn descriptors_at_exit(report: &str) -> Option<(u32, u32)> {
    let summary = report.split("FILE DESCRIPTORS: ").nth(1)?;
    let (open, rest) = summary.split_once(" open (")?;
    let (inherited, _) = rest.split_once(" inherited)")?;
    Some((open.trim().parse().ok()?, inherited.trim().parse().ok()?))
}

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// A program that opens `/dev/null` and discards the `File` with a wildcard arm.
fn file_source(ty: &str) -> String {
    let bytes = "/dev/null"
        .bytes()
        .map(|byte| format!("append(ins raw, {byte});"))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "import {{ open std::fs, open std::io, open std::path }};\n\n\
         \"\"\"Makes a path from raw bytes.\"\"\"\n\
         verb make_path(dat raw: Buffer) -> Path {{\n    \
         erg fallback = Path {{ storage: Buffer[1], platform: PathPlatform.Posix, length: 0, capacity: 1, terminated: 1, }};\n    \
         erg result = path_from_posix(storage: dat raw);\n    \
         return case dat result {{ Result.Ok(value) => value, Result.Err(_) => fallback, }};\n}}\n\n\
         \"\"\"Opens a file and discards it with a wildcard arm.\"\"\"\n\
         meta effect(\"filesystem\", \"blocking\")\nverb main() -> Int {{\n    \
         erg raw = Buffer[0];\n    {bytes} append(ins raw, 0);\n    erg path = make_path(raw: dat raw);\n    \
         erg opened: Result[{ty}, IoError] = file_open(path: abs path);\n    \
         return case dat opened {{\n        Result.Ok(_) => 0,\n        Result.Err(_) => 1,\n    }};\n}}\n"
    )
}

/// REQ-CLEAN-0001, BUG-0190
#[test]
fn a_discarded_file_is_closed_whether_or_not_its_type_is_qualified() {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    for ty in ["File", "fs::File"] {
        let root = project(&[("main.act", file_source(ty))]);
        for backend in backends() {
            let binary = build(&root, backend);
            let output = Command::new("valgrind")
                .arg("--track-fds=yes")
                .arg(&binary)
                .output()
                .expect("valgrind");
            let report = String::from_utf8_lossy(&output.stderr);
            // The process inherits as many descriptors as its parent holds, so every open
            // descriptor at exit must be an inherited one; the count itself varies.
            let (open, inherited) = descriptors_at_exit(&report)
                .unwrap_or_else(|| panic!("`{ty}` on {backend}: no descriptor summary: {report}"));
            assert_eq!(open, inherited, "`{ty}` on {backend} left a descriptor open: {report}");
        }
        let _ = fs::remove_dir_all(root);
    }
}
