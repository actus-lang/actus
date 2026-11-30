//! Bug #150: a `case` value declared `u8` whose arm is an `if` of unsuffixed
//! integer literals builds and runs on every back end that is built in, and
//! the arm that is taken gives its value (ADR-0119).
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

/// A number no other call in this test process has used.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Builds `source` on every back end that is built in, runs it and checks the
/// printed lines.
fn assert_output(label: &str, source: &str, expected: &[&str]) {
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-case-literal-arms-{label}-{backend}-{}", unique_suffix()));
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
        let output = Command::new(&binary).output().expect("run the program");
        let lines: Vec<String> =
            String::from_utf8_lossy(&output.stdout).lines().map(str::to_owned).collect();
        assert_eq!(lines, expected, "{label} on {backend}");
        assert_eq!(output.status.code(), Some(0), "{label} on {backend}");
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(binary);
        ran += 1;
    }
    assert!(ran > 0, "{label}: no back end is built in");
}

/// BUG-0150
#[test]
fn an_if_of_literals_in_a_case_arm_gives_the_value_of_the_taken_branch() {
    assert_output(
        "if-in-case",
        "verb pick(erg c: Int, erg d: Int) -> u8 {
    return case c { 0 => if d == 1 { 8 } else { 9 }, _ => 1, };
}
verb main() -> Int {
    println(int: pick(c: 0, d: 1) as Int);
    println(int: pick(c: 0, d: 2) as Int);
    println(int: pick(c: 5, d: 1) as Int);
    erg x: u8 = case 0 { 0 => if 1 == 1 { 8 } else { 9 }, _ => 1, };
    println(int: x as Int);
    return 0;
}",
        &["8", "9", "1", "8"],
    );
}

/// BUG-0150
#[test]
fn a_case_or_an_if_in_an_if_in_a_case_arm_gives_the_value_of_the_taken_branch() {
    assert_output(
        "deeper",
        "verb main() -> Int {
    erg c: Int = 0;
    erg d: Int = 2;
    erg a: u8 = case c { 0 => if d == 1 { if d == 2 { 7 } else { 8 } } else { 9 }, _ => 1, };
    erg b: u8 = case c { 0 => case d { 2 => if d == 1 { 5 } else { 6 }, _ => 2, }, _ => 1, };
    erg e: u8 = case c { 1 => 3, _ => if d == 2 { 4 } else { 10 }, };
    erg f: u8 = if c == 0 { case d { 2 => 11, _ => 12, } } else { 13 };
    println(int: a as Int);
    println(int: b as Int);
    println(int: e as Int);
    println(int: f as Int);
    return 0;
}",
        &["9", "6", "4", "11"],
    );
}
