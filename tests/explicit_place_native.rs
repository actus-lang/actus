//! The explicit form of the arena intrinsic, `place(arena: ins a, value: v)`
//! (ADR-0134, REQ-OWN-0081), runs on every back end that is built in and does
//! what the method form `a.place(value: v)` does: the same values are placed
//! and read, with the same output, and nothing leaks under valgrind.
//!
//! `raw_slice` has no native lowering in either spelling, so it has no
//! execution test here; its explicit form is covered by the semantic tests.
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

/// A number no other call in this test process has used, so tests that run in
/// parallel never share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// What one run of a program printed and returned, on one back end.
struct Run {
    backend: &'static str,
    stdout: String,
    code: i32,
}

/// Builds `source` on every back end and runs it, under valgrind when
/// `valgrind` is true.
fn run_on_every_backend(label: &str, source: &str, valgrind: bool) -> Vec<Run> {
    let mut runs = Vec::new();
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-explicit-place-{label}-{backend}-{}", unique_suffix()));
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
                .arg(&binary)
                .output()
                .expect("start valgrind")
        } else {
            Command::new(&binary).output().expect("run the program")
        };
        runs.push(Run {
            backend,
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            code: output.status.code().unwrap_or(-1),
        });
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(binary);
    }
    runs
}

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

const PRELUDE: &str = "struct Node { value: Int, } struct Pool { erg slots: Arena[64], } ";

const LOCAL_EXPLICIT: &str = "verb main() -> Int { erg arena: Arena[64] = Arena[64](); erg first = place(arena: ins arena, value: Node { value: 20, }); erg second = place(arena: ins arena, value: Node { value: 22, }); print(first.value); print(second.value); return first.value + second.value; }";
const LOCAL_METHOD: &str = "verb main() -> Int { erg arena: Arena[64] = Arena[64](); erg first = arena.place(value: Node { value: 20, }); erg second = arena.place(value: Node { value: 22, }); print(first.value); print(second.value); return first.value + second.value; }";
const PARAMETER_EXPLICIT: &str = "verb fill(ins held: Arena[64]) -> Int { erg first = place(arena: ins held, value: Node { value: 20, }); erg second = place(arena: ins held, value: Node { value: 22, }); return first.value + second.value; } verb main() -> Int { erg arena: Arena[64] = Arena[64](); return fill(held: ins arena); }";
const HOLDER_EXPLICIT: &str = "verb main() -> Int { erg pool = Pool { slots: Arena[64](), }; erg first = place(arena: ins pool.slots, value: Node { value: 20, }); erg second = place(arena: ins pool.slots, value: Node { value: 22, }); return first.value + second.value; }";

fn every_run_returns_42(label: &str, body: &str, valgrind: bool) {
    let runs = run_on_every_backend(label, &format!("{PRELUDE}{body}"), valgrind);
    assert_eq!(runs.len(), BACKENDS_BUILT);
    for run in runs {
        assert_eq!(run.code, 42, "{label} on {}", run.backend);
    }
}

/// REQ-OWN-0081
#[test]
fn places_and_reads_values_through_the_explicit_form_on_a_local_arena() {
    every_run_returns_42("local", LOCAL_EXPLICIT, false);
}

/// REQ-OWN-0081
#[test]
fn places_through_the_explicit_form_on_an_ins_arena_parameter() {
    every_run_returns_42("parameter", PARAMETER_EXPLICIT, false);
}

/// REQ-OWN-0081
#[test]
fn places_through_the_explicit_form_on_a_holder_field() {
    every_run_returns_42("holder", HOLDER_EXPLICIT, false);
}

/// REQ-OWN-0081
#[test]
fn the_explicit_form_prints_what_the_method_form_prints() {
    let explicit =
        run_on_every_backend("alike-explicit", &format!("{PRELUDE}{LOCAL_EXPLICIT}"), false);
    let method = run_on_every_backend("alike-method", &format!("{PRELUDE}{LOCAL_METHOD}"), false);
    assert_eq!(explicit.len(), BACKENDS_BUILT);
    for (explicit, method) in explicit.iter().zip(&method) {
        assert_eq!(explicit.stdout, "20\n22\n", "explicit on {}", explicit.backend);
        assert_eq!(explicit.stdout, method.stdout, "on {}", explicit.backend);
        assert_eq!(explicit.code, method.code, "on {}", explicit.backend);
    }
}

/// REQ-OWN-0081, REQ-CLEAN-0054
#[test]
fn the_explicit_form_has_no_leak_and_no_double_free_under_valgrind() {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    for (label, body) in [("parameter", PARAMETER_EXPLICIT), ("holder", HOLDER_EXPLICIT)] {
        every_run_returns_42(&format!("valgrind-{label}"), body, true);
    }
}
