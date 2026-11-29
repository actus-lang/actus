//! A scalar is copied by a binding and stays usable (ADR-0126). The program
//! is built and run on every back end that is built in.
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
        .join(format!("actus-scalar-values-{label}-{backend}-{}", unique_suffix()));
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

/// REQ-COPY-0018
#[test]
fn a_bound_scalar_and_its_source_hold_the_same_value() {
    let source = "verb main() -> Int {
    erg a: Int = 1;
    erg b = a;
    return a + b;
}";
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        assert_eq!(run("bind", backend, source), Some(2), "bind on {backend}");
        ran += 1;
    }
    assert!(ran > 0 || cfg!(not(any(feature = "llvm", feature = "cranelift"))), "no back end ran");
}

/// REQ-COPY-0018, REQ-COPY-0019
#[test]
fn a_scalar_parameter_is_usable_after_binding_it() {
    let source = "verb twice(erg n: Int) -> Int { erg m = n; return n + m; }
verb main() -> Int { erg a: Int = 3; return twice(n: a); }";
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        assert_eq!(run("param", backend, source), Some(6), "param on {backend}");
    }
}

/// REQ-COPY-0022
#[test]
fn a_scalar_expression_is_accepted_by_an_erg_parameter() {
    let source = "verb take(erg n: Int) -> Int { return n; }
verb main() -> Int { erg a: Int = 1; return take(n: a + 1) + a; }";
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        assert_eq!(run("expression", backend, source), Some(3), "expression on {backend}");
    }
}
