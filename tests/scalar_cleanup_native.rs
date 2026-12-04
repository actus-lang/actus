//! A scalar is a value and is never released (ADR-0126), so a verb that declares scalars next to
//! a `Buffer` runs on every back end that is built in, returns its value, and releases the
//! buffer exactly once. The release is observed by valgrind when it is installed.
#![cfg(unix)]

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A number no other call in this test process has used, so tests that run in parallel never
/// share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
#[cfg(feature = "cranelift")]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(feature = "cranelift"))]
const CRANELIFT: Option<&str> = None;

/// The verb declares an `erg` parameter and three scalar bindings of different types next to a
/// buffer, and leaves through a `return` that is taken only when the flag holds.
const SOURCE: &str = "\"\"\"Adds the scalars and returns the sum while a buffer is live.\"\"\"\n\
verb work(erg n: Int) -> Int { erg count = 1; erg flag = true; erg wide: u64 = 7; \
erg buffer = Buffer[2]; if flag { return n + count + wide as Int; } return 0; }\n\
\"\"\"Entry point that returns the sum computed by work.\"\"\"\n\
verb main() -> Int { return work(n: 34); }\n";

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// Builds `SOURCE` on `backend` and returns the exit status of the program, run under valgrind
/// when `valgrind` is set (a leak or an invalid free then reports 99).
fn build_and_run(backend: &str, valgrind: bool) -> i32 {
    let root =
        std::env::temp_dir().join(format!("actus-scalar-cleanup-{backend}-{}", unique_suffix()));
    let input = root.with_extension("act");
    let binary = root.with_extension("bin");
    fs::write(&input, SOURCE).expect("write fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .output()
        .expect("start the build");
    assert!(build.status.success(), "{backend}: {}", String::from_utf8_lossy(&build.stderr));
    let output = if valgrind {
        Command::new("valgrind")
            .args(["--error-exitcode=99", "--leak-check=full", "--errors-for-leak-kinds=all"])
            .arg(&binary)
            .output()
            .expect("start valgrind")
    } else {
        Command::new(&binary).output().expect("run the program")
    };
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(binary);
    output.status.code().unwrap_or(-1)
}

/// REQ-CLEAN-0053, BUG-0182
#[test]
fn a_verb_mixing_scalars_and_a_buffer_returns_its_value() {
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        assert_eq!(build_and_run(backend, false), 42, "{backend}");
    }
}

/// REQ-CLEAN-0053, BUG-0182
#[test]
fn a_verb_mixing_scalars_and_a_buffer_releases_the_buffer_exactly_once() {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        assert_eq!(build_and_run(backend, true), 42, "{backend}: leak or invalid free");
    }
}
