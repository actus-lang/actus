//! A user enum payload may be an `abs` view of its source (ADR-0046 2.3), like
//! an `abs` struct field or an `Option[abs T]` payload. Each program is built
//! and run on every back end that is built in, and the rejected forms are
//! checked through the CLI so that the diagnostic code is part of the contract.
#![cfg(unix)]

use std::fs;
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
        .join(format!("actus-enum-view-payloads-{label}-{backend}-{}", unique_suffix()));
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

fn check(label: &str, source: &str) -> Output {
    let input = std::env::temp_dir()
        .join(format!("actus-enum-view-payloads-check-{label}-{}", unique_suffix()))
        .with_extension("act");
    fs::write(&input, source).expect("write fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", input.to_str().unwrap()])
        .output()
        .expect("start actus");
    let _ = fs::remove_file(input);
    output
}

/// REQ-VIEW-0018
#[test]
fn a_view_payload_is_built_and_read_through_a_case() {
    assert_exit_code(
        "case",
        "enum Slot { Held(abs Buffer), Empty, }
verb main() -> Int {
    erg source: Buffer = Buffer[42];
    erg slot = Slot.Held(source);
    return case slot { Slot.Held(inner) => buffer_length(abs inner), Slot.Empty => 0, };
}",
        42,
    );
}

#[test]
fn a_view_payload_holder_is_passed_as_abs_to_a_verb() {
    assert_exit_code(
        "pass",
        "enum Slot { Held(abs Buffer), Empty, }
verb length_of(abs slot: Slot) -> Int {
    return case slot { Slot.Held(inner) => buffer_length(abs inner), Slot.Empty => 0, };
}
verb main() -> Int {
    erg source: Buffer = Buffer[42];
    erg slot = Slot.Held(source);
    return length_of(slot: abs slot);
}",
        42,
    );
}

#[test]
fn a_view_payload_variant_without_a_payload_is_read_as_empty() {
    assert_exit_code(
        "empty",
        "enum Slot { Held(abs Buffer), Empty, }
verb main() -> Int {
    erg slot = Slot.Empty;
    return case slot { Slot.Held(inner) => buffer_length(abs inner), Slot.Empty => 7, };
}",
        7,
    );
}

#[test]
fn a_named_view_payload_field_is_built_and_read_through_a_case() {
    assert_exit_code(
        "named",
        "enum Slot { Held { b: abs Buffer, n: Int, }, Empty, }
verb main() -> Int {
    erg source: Buffer = Buffer[40];
    erg slot = Slot.Held(b: source, n: 2);
    return case slot {
        Slot.Held { b: view, n: count } => buffer_length(abs view) + count,
        Slot.Empty => 0,
    };
}",
        42,
    );
}

#[test]
fn check_rejects_using_a_source_while_a_view_payload_holds_it() {
    let output = check(
        "frozen",
        "enum Slot { Held(abs Buffer), Empty, }
verb main() {
    erg source: Buffer = Buffer[4];
    erg slot = Slot.Held(source);
    drop(source);
}",
    );
    assert!(!output.status.success(), "the source must stay frozen");
    assert!(String::from_utf8_lossy(&output.stderr).contains("E1009"));
}

/// REQ-VIEW-0019
#[test]
fn check_rejects_a_scalar_view_payload() {
    let output = check("scalar", "enum Slot { Held(abs Int), Empty, }\nverb main() {}\n");
    assert!(!output.status.success(), "a scalar has no view");
    assert!(String::from_utf8_lossy(&output.stderr).contains("E1147"));
}

#[test]
fn check_rejects_a_view_of_a_local_returned_in_a_holder() {
    let output = check(
        "escape",
        "enum Slot { Held(abs Buffer), Empty, }
verb leak() -> Slot {
    erg local: Buffer = Buffer[4];
    return Slot.Held(local);
}
verb main() {}",
    );
    assert!(!output.status.success(), "the view would dangle");
    assert!(String::from_utf8_lossy(&output.stderr).contains("E1018"));
}
