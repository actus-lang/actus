//! An unsuffixed integer literal takes the type of the struct field, enum
//! payload or declared `if` value it is placed in (ADR-0119). Each program is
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
        .join(format!("actus-literal-contexts-{label}-{backend}-{}", unique_suffix()));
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
fn a_literal_stored_in_a_u8_field_keeps_its_value() {
    assert_exit_code(
        "field",
        "struct S { a: u8, }
verb main() -> Int { erg s = S { a: 200, }; return s.a as Int - 158; }",
        42,
    );
}

#[test]
fn a_literal_assigned_to_a_u8_field_keeps_its_value() {
    assert_exit_code(
        "assign",
        "struct S { a: u8, }
verb main() -> Int { erg s = S { a: 1, }; s.a = 200; return s.a as Int - 158; }",
        42,
    );
}

#[test]
fn a_literal_in_an_enum_payload_keeps_its_value() {
    assert_exit_code(
        "payload",
        "enum E { V(u8), N, }
verb main() -> Int {
    erg e = E.V(200);
    return case e { E.V(n) => n as Int - 158, E.N => 0, };
}",
        42,
    );
}

#[test]
fn the_literal_arms_of_an_if_value_take_the_declared_type() {
    assert_exit_code(
        "if-value",
        "verb main() -> Int {
    erg c: Bool = true;
    erg a: u8 = if c { 200 } else { 1 };
    return a as Int - 158;
}",
        42,
    );
}

#[test]
fn the_literal_arms_of_an_else_branch_take_the_declared_type() {
    assert_exit_code(
        "else-value",
        "verb main() -> Int {
    erg c: Bool = false;
    erg a: u8 = if c { 1 } else { 200 };
    return a as Int - 158;
}",
        42,
    );
}
