//! BUG-0166: a `case` guard may compare a binding with a variant that has no
//! payload, `m == Mode.Idle` or `m != Mode.Idle()`. The variant names a value
//! and reads no binding, so the guard stays read-only (ADR-0016). A variant
//! with a payload in a guard stays `E1062`, and a guard that is only a variant
//! is not `Bool` (`E1063`). The tests drive the CLI so the code is the contract.
#![cfg(unix)]

use std::fs;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn check(label: &str, source: &str) -> Output {
    let input = std::env::temp_dir()
        .join(format!("actus-guard-constructor-{label}-{}", unique_suffix()))
        .with_extension("act");
    fs::write(&input, source).expect("write fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", input.to_str().unwrap()])
        .output()
        .expect("start actus");
    let _ = fs::remove_file(input);
    output
}

/// A `case` over a `Shape` whose first arm is guarded by `guard`, which may
/// read the parameter `m: Mode` and the payload `r`.
fn guarded_area(guard: &str) -> String {
    format!(
        "enum Mode {{ Idle, Busy, }}\nenum Shape {{ Circle(Int), Dot, }}\n\
         verb area(abs s: Shape, abs m: Mode) -> Int {{ return case s {{ \
         Shape.Circle(r) if {guard} => 1, Shape.Circle(r) => 2, Shape.Dot => 3, }}; }}\n\
         verb main() {{}}"
    )
}

fn assert_accepted(label: &str, guard: &str) {
    let output = check(label, &guarded_area(guard));
    assert!(output.status.success(), "{guard}: {}", String::from_utf8_lossy(&output.stderr));
}

fn rejected_stderr(label: &str, guard: &str) -> String {
    let output = check(label, &guarded_area(guard));
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success(), "{guard} was accepted");
    stderr
}

/// REQ-VIEW-0008, REQ-OWN-0011, BUG-0166
#[test]
fn a_guard_may_compare_with_a_variant_without_a_payload() {
    assert_accepted("equal", "m == Mode.Idle");
}

/// REQ-VIEW-0008, REQ-OWN-0011, BUG-0166
#[test]
fn a_guard_may_compare_with_a_variant_written_with_empty_parentheses() {
    assert_accepted("equal-parentheses", "m == Mode.Idle()");
}

/// REQ-VIEW-0008, REQ-OWN-0011, BUG-0166
#[test]
fn a_guard_may_test_inequality_with_a_variant_without_a_payload() {
    assert_accepted("not-equal", "m != Mode.Busy");
}

/// REQ-OWN-0011, BUG-0166
#[test]
fn a_variant_with_a_payload_in_a_guard_stays_rejected() {
    let stderr = rejected_stderr("payload", "r == 1 && Shape.Circle(1) == Shape.Dot");
    assert!(stderr.contains("error[E1062]"), "{stderr}");
    assert!(stderr.contains("case guard `Circle` must be read-only"), "{stderr}");
}

/// REQ-TYPE-0001, BUG-0166
#[test]
fn a_guard_that_is_only_a_variant_is_not_bool() {
    let stderr = rejected_stderr("only-variant", "Mode.Idle");
    assert!(stderr.contains("error[E1063]"), "{stderr}");
    assert!(stderr.contains("case guard must return `Bool`, found `Mode`"), "{stderr}");
}

/// BUG-0166
#[test]
fn a_variant_in_a_guard_is_never_reported_as_an_unknown_field() {
    let stderr = rejected_stderr("other-type", "r == Shape.Dot");
    assert!(!stderr.contains("E1031"), "{stderr}");
    assert!(stderr.contains("error[E1025]"), "{stderr}");
}
