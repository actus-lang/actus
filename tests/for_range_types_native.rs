//! A `for` over a range counts with an integer type of the language (ADR-0061, REQ-TYPE-0053).
//! Each program counts a range of one integer type with the type written on the binding, with
//! the type taken from the start of the range and over the elements of an array, and exits with
//! the number of iterations. It runs on every back end that is built in. Ranges of `u128` and
//! `i128` are accepted by the analysis and are not lowered by either back end, so they do not
//! run here.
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

const BACKENDS_BUILT: usize =
    cfg!(feature = "llvm") as usize + cfg!(feature = "cranelift") as usize;

/// The integer types whose ranges both back ends lower, with the end of the range that each
/// program counts to: the narrowest types hold no larger number.
const COUNTED: [(&str, i32); 14] = [
    ("Int", 5),
    ("Usize", 5),
    ("u1", 1),
    ("u7", 5),
    ("u8", 5),
    ("u16", 5),
    ("u32", 5),
    ("u64", 5),
    ("i2", 1),
    ("i8", 5),
    ("i16", 5),
    ("i32", 5),
    ("i37", 5),
    ("i64", 5),
];

/// A number no other call in this test process has used, so tests that run in parallel never
/// share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Builds `source` on every back end that is built in and runs it; each run must exit with
/// `expected`. Returns how many back ends ran.
fn run_on_every_backend(label: &str, source: &str, expected: i32) -> usize {
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-for-range-types-{label}-{backend}-{}", unique_suffix()));
        let input = root.with_extension("act");
        let binary = root.with_extension("bin");
        fs::write(&input, source).expect("write fixture");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
            .arg(&binary)
            .output()
            .expect("start the build");
        let _ = fs::remove_file(&input);
        assert!(
            build.status.success(),
            "{label} on {backend}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let output = Command::new(&binary).output().expect("run the program");
        let _ = fs::remove_file(&binary);
        assert_eq!(output.status.code(), Some(expected), "{label} on {backend}");
        ran += 1;
    }
    ran
}

/// REQ-TYPE-0053
#[test]
fn a_range_of_each_integer_type_runs_with_the_type_written_on_the_binding() {
    for (integer, end) in COUNTED {
        let source = format!(
            "verb main() -> Int {{ erg total = 0; for erg i: {integer} in 0..{end} {{ total += 1; }} \
             erg low: {integer} = 0; erg high: {integer} = {end}; \
             for erg k: {integer} in low..high {{ total += 1; }} return total; }}"
        );
        assert_eq!(run_on_every_backend(integer, &source, 2 * end), BACKENDS_BUILT, "{integer}");
    }
}

/// REQ-TYPE-0053
#[test]
fn a_range_of_each_integer_type_runs_with_the_type_of_its_start() {
    for (integer, end) in COUNTED {
        let source = format!(
            "verb main() -> Int {{ erg total = 0; erg low: {integer} = 0; erg high: {integer} = {end}; \
             for erg i in low..high {{ total += 1; }} for erg k in low..{end} {{ total += 1; }} \
             return total; }}"
        );
        assert_eq!(run_on_every_backend(integer, &source, 2 * end), BACKENDS_BUILT, "{integer}");
    }
}

/// A declared type with the name of an integer type takes part in the same program, and the
/// loop beside it counts with a number.
/// REQ-TYPE-0053
#[test]
fn a_range_runs_beside_a_declared_type_named_like_an_integer() {
    let source = "struct Usize { n: Int, } verb read(abs v: Usize) -> Int { return v.n; } \
                  verb main() -> Int { erg held = Usize { n: 4, }; erg total = 0; \
                  for erg i: u32 in 0..3 { total += 1; } for erg k in 0..2 { total += k; } \
                  return total + read(v: abs held); }";
    assert_eq!(run_on_every_backend("beside", source, 8), BACKENDS_BUILT);
}

const TICKET: &str = "struct Ticket { n: Int, b: Buffer, } \
     verb make(erg n: Int) -> Ticket { return Ticket { n: n, b: Buffer[2], }; } \
     verb take(dat t: Ticket) -> Int { return t.n; } ";

/// The start of a range hands an owner over once, whether the binding declares its type or takes
/// that of the start, so both loops count the same numbers.
/// REQ-TYPE-0053
#[test]
fn the_start_of_a_range_hands_its_owner_over_once() {
    for (start, expected) in [
        ("take(t: dat t)", 6),
        ("(take(t: dat t))", 6),
        ("take(t: dat t) + 1", 5),
        ("if c { take(t: dat t) } else { 2 }", 6),
        ("if c { take(t: dat t) } else { take(t: dat t) }", 6),
        ("case c { true => take(t: dat t), _ => 3, }", 6),
    ] {
        for binding in ["erg i", "erg i: Int"] {
            let source = format!(
                "{TICKET} verb count(erg c: Bool) -> Int {{ erg t = make(n: 1); erg s = 0; \
                 for {binding} in {start}..4 {{ s += i; }} return s; }} \
                 verb main() -> Int {{ return count(c: true); }}"
            );
            assert_eq!(run_on_every_backend("handed", &source, expected), BACKENDS_BUILT);
        }
    }
}

/// A start whose every arm leaves is built, and the loop never runs.
/// REQ-TYPE-0053, REQ-TYPE-0070
#[test]
fn a_range_whose_start_leaves_is_built() {
    for start in [
        "(if c { return 1; } else { return 2; })",
        "(case c { true => { return 1; }, _ => { return 2; }, })",
        "-(if c { return 1; } else { return 2; })",
    ] {
        let source = format!(
            "verb f(erg c: Bool) -> Int {{ for erg i in {start}..3 {{ println(int: i); }} \
             return 9; }} verb main() -> Int {{ return f(c: true); }}"
        );
        assert_eq!(run_on_every_backend("leaves", &source, 1), BACKENDS_BUILT);
    }
}
