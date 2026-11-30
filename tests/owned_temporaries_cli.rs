//! A fresh owned value is accepted as an `erg` or `dat` argument without a
//! binding (ADR-0129, bug #133). These tests drive the CLI so that the
//! diagnostic codes and the exit status are part of the contract, and run the
//! accepted forms on every back end that is built in: the callee owns the
//! temporary and releases it exactly once, the caller releases nothing,
//! observed by the output of a `Drop` role and by valgrind when it is
//! installed.
#![cfg(unix)]

use std::fs;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A number no other call in this test process has used, so tests that run in
/// parallel never share a temporary file.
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

fn actus(label: &str, command: &str, source: &str) -> Output {
    let input = std::env::temp_dir()
        .join(format!("actus-owned-temporary-{label}-{}", unique_suffix()))
        .with_extension("act");
    fs::write(&input, source).expect("write fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([command, input.to_str().unwrap()])
        .output()
        .expect("start actus");
    let _ = fs::remove_file(input);
    output
}

/// Builds `source` on every back end and returns each run's stdout, status
/// code and, when `valgrind` is true and installed, the valgrind exit code.
fn run_on_every_backend(label: &str, source: &str, valgrind: bool) -> Vec<(String, String, i32)> {
    let mut runs = Vec::new();
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-owned-temporary-{label}-{backend}-{}", unique_suffix()));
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
        let output = if valgrind {
            Command::new("valgrind")
                .args(["--error-exitcode=99", "--leak-check=full", "--errors-for-leak-kinds=all"])
                .arg("--show-leak-kinds=all")
                .arg(&binary)
                .output()
                .expect("start valgrind")
        } else {
            Command::new(&binary).output().expect("run the program")
        };
        runs.push((
            backend.to_owned(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            output.status.code().unwrap_or(-1),
        ));
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(binary);
    }
    runs
}

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

const PRELUDE: &str = "struct Holder { erg bytes: Buffer, } enum Slot { Full(Int), Held(Holder), Empty, } \
verb make() -> Holder { return Holder { bytes: Buffer[8], }; } \
verb sink(dat h: Holder) -> Int { return 1; } verb keep(erg h: Holder) -> Int { return 2; } \
verb slot_value(erg s: Slot) -> Int { return case dat s { Slot.Full(n) => n, Slot.Held(h) => 3, Slot.Empty => 0, }; } \
verb slot_dat(dat s: Slot) -> Int { return case dat s { Slot.Full(n) => n, Slot.Held(h) => 3, Slot.Empty => 0, }; } ";

/// The three accepted forms of the contract, each as the body of `main` and
/// the exit status it must return.
const PROGRAMS: [(&str, &str, i32); 3] = [
    ("dat-struct-literal", "return sink(h: dat Holder { bytes: Buffer[4], });", 1),
    ("erg-call-result", "return keep(h: erg make());", 2),
    (
        "enum-payload",
        "return slot_value(s: erg Slot.Full(7)) + slot_value(s: erg Slot.Held(make())) \
+ slot_dat(s: dat Slot.Empty);",
        10,
    ),
];

/// REQ-OWN-0041
#[test]
fn check_rejects_a_value_somebody_else_holds() {
    let views = "struct Plain { x: Int, } verb read(abs p: Plain) -> abs Plain { return p; } \
verb take(erg p: Plain) -> Int { return p.x; } verb give(dat p: Plain) -> Int { return p.x; } ";
    for (label, body, code) in [
        ("erg-ref", "erg q = Plain { x: 1, }; return take(p: erg ref q);", "E1016"),
        ("erg-abs-call", "erg q = Plain { x: 1, }; return take(p: erg read(p: abs q));", "E1016"),
        ("dat-ref", "erg q = Plain { x: 1, }; return give(p: dat ref q);", "E1010"),
        ("dat-abs-call", "erg q = Plain { x: 1, }; return give(p: dat read(p: abs q));", "E1010"),
    ] {
        let output = actus(label, "check", &format!("{views}verb main() -> Int {{ {body} }}"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{label}: must be rejected");
        assert!(stderr.contains(code), "{label}: {stderr}");
    }
}

/// REQ-DIAG-0005
#[test]
fn check_names_the_construct_a_dat_argument_rejects() {
    let source = "struct Plain { x: Int, } verb give(dat p: Plain) -> Int { return p.x; } \
verb main() -> Int { erg q = Plain { x: 1, }; return give(p: dat ref q); }";
    let output = actus("message", "check", source);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("E1010"), "{stderr}");
    assert!(stderr.contains("invalid dat argument `ref view`"), "{stderr}");
    assert!(!stderr.contains("`expression`"), "{stderr}");
}

/// REQ-OWN-0039
#[test]
fn native_run_of_an_owned_temporary_returns_the_callee_result() {
    for (label, body, expected) in PROGRAMS {
        let source = format!("{PRELUDE}verb main() -> Int {{ {body} }}");
        for (backend, _, code) in run_on_every_backend(label, &source, false) {
            assert_eq!(code, expected, "{label} on {backend}");
        }
    }
}

/// REQ-OWN-0039
#[test]
fn native_run_of_an_owned_temporary_releases_it_once_in_the_callee() {
    let tracked = "struct Tracker { id: Int, } \
perform Drop for Tracker { verb drop(ins self: Tracker) { println(int: self.id); } } \
verb sink(dat t: Tracker) { println(int: 7); } verb keep(erg t: Tracker) { println(int: 8); } \
verb make() -> Tracker { return Tracker { id: 3, }; } ";
    let body = "sink(t: dat Tracker { id: 1, }); keep(t: erg make()); println(int: 9);";
    let source = format!("{tracked}verb main() -> Int {{ {body} return 42; }}");
    for (backend, stdout, code) in run_on_every_backend("drop-once", &source, false) {
        assert_eq!(code, 42, "{backend}");
        // Each callee prints its marker and then releases the value it owns.
        assert_eq!(stdout, "7\n1\n8\n3\n9\n", "{backend}");
    }
}

/// REQ-OWN-0039
#[test]
fn native_run_of_an_owned_temporary_has_no_double_free_and_no_leak() {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    for (label, body, expected) in PROGRAMS {
        let source = format!("{PRELUDE}verb main() -> Int {{ {body} }}");
        for (backend, _, code) in run_on_every_backend(label, &source, true) {
            assert_eq!(
                code, expected,
                "{label} on {backend}: valgrind reported an error or a leak"
            );
        }
    }
}

/// REQ-OWN-0040
#[test]
fn an_aggregate_if_as_an_erg_argument_is_rejected_by_check_on_every_back_end() {
    let source = "struct Plain { x: Int, } verb take(erg p: Plain) -> Int { return p.x; } \
verb main() -> Int { erg c: Int = 1; \
return take(p: erg if c == 1 { Plain { x: 1, } } else { Plain { x: 2, } }); }";
    let check = actus("if-check", "check", source);
    assert!(!check.status.success());
    assert!(String::from_utf8_lossy(&check.stderr).contains("E1016"));
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let input = std::env::temp_dir()
            .join(format!("actus-owned-temporary-if-{backend}-{}", unique_suffix()))
            .with_extension("act");
        fs::write(&input, source).expect("write fixture");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
            .arg(input.with_extension("bin"))
            .output()
            .expect("start the build");
        let _ = fs::remove_file(&input);
        let stderr = String::from_utf8_lossy(&build.stderr);
        assert!(!build.status.success(), "{backend}: must be rejected");
        assert!(stderr.contains("E1016"), "{backend}: {stderr}");
        assert!(!stderr.contains("semantic lowering"), "{backend}: internal error: {stderr}");
    }
}
