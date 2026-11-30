//! An enum payload may be a struct declared after the enum. Each program is
//! built and run on every back end that is built in.
#![cfg(unix)]

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
#[cfg(feature = "cranelift")]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(feature = "cranelift"))]
const CRANELIFT: Option<&str> = None;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Builds `source` on `backend` and returns the exit status of the program.
fn run(label: &str, backend: &str, source: &str) -> Option<i32> {
    let root = std::env::temp_dir()
        .join(format!("actus-enum-payload-types-{label}-{backend}-{}", unique_suffix()));
    let input = root.with_extension("act");
    let binary = root.with_extension("bin");
    fs::write(&input, source).expect("write fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .output()
        .expect("start the build");
    assert!(
        build.status.success(),
        "{label} on {backend}: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let status = Command::new(&binary).status().expect("run the program");
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(binary);
    status.code()
}

/// Runs `source` on every back end that is built in and checks the exit code.
fn assert_exit_code(label: &str, source: &str, expected: i32) {
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        assert_eq!(run(label, backend, source), Some(expected), "{label} on {backend}");
        ran += 1;
    }
    assert!(ran > 0 || cfg!(not(any(feature = "llvm", feature = "cranelift"))), "no back end ran");
}

#[test]
fn a_struct_payload_declared_after_the_enum_is_built_and_read() {
    assert_exit_code(
        "after",
        "enum Mine { A(Inner), B, }
struct Inner { x: Int, }
verb main() -> Int {
    erg m = Mine.A(Inner { x: 40, });
    return case m { Mine.A(inner) => inner.x + 2, Mine.B => 0, };
}",
        42,
    );
}

#[test]
fn a_struct_payload_declared_before_the_enum_is_built_and_read() {
    assert_exit_code(
        "before",
        "struct Inner { x: Int, }
enum Mine { A(Inner), B, }
verb main() -> Int {
    erg m = Mine.A(Inner { x: 40, });
    return case m { Mine.A(inner) => inner.x + 2, Mine.B => 0, };
}",
        42,
    );
}
