//! Native execution of programs that give an arena away before its scope ends
//! (ADR-0027, ADR-0030). Only the live owner is cleaned up, so every program
//! returns the sum of its placed values on each back end that is built in.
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

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn run_on_every_backend(label: &str, source: &str) -> usize {
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-arena-cleanup-{label}-{backend}-{}", unique_suffix()));
        let input = root.with_extension("act");
        let output = root.with_extension("bin");
        fs::write(&input, source).expect("write arena fixture");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
            .arg(&output)
            .output()
            .expect("start the build");
        assert!(
            build.status.success(),
            "{label} on {backend}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let status = Command::new(&output).status().expect("run the program");
        assert_eq!(status.code(), Some(42), "{label} on {backend}");
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(output);
        ran += 1;
    }
    ran
}

const PRELUDE: &str = "struct Node { value: Int, } struct Holder { erg held: Arena[64], } \
verb take(dat held: Arena[64]) {} verb lend(ins held: Arena[64]) {} \
verb pass(dat held: Arena[64]) -> Arena[64] { return held; } ";

#[test]
fn keeps_placed_values_intact_after_a_loan_and_a_move_into_a_callee() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{ erg arena: Arena[64] = Arena[64](); erg first = place(arena: ins arena, value: Node {{ value: 20, }}); lend(held: ins arena); erg second = place(arena: ins arena, value: Node {{ value: 22, }}); erg total = first.value + second.value; take(held: dat arena); return total; }}"
    );
    assert_eq!(run_on_every_backend("callee", &source), BACKENDS_BUILT);
}

#[test]
fn keeps_placed_values_intact_after_a_move_into_a_struct_field() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{ erg arena: Arena[64] = Arena[64](); erg first = place(arena: ins arena, value: Node {{ value: 40, }}); erg total = first.value; erg holder = Holder {{ held: arena, }}; return total + 2; }}"
    );
    assert_eq!(run_on_every_backend("field", &source), BACKENDS_BUILT);
}

#[test]
fn places_through_the_binding_an_arena_moved_into() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{ erg arena: Arena[64] = Arena[64](); erg other = arena; erg first = place(arena: ins other, value: Node {{ value: 20, }}); erg second = place(arena: ins other, value: Node {{ value: 22, }}); return first.value + second.value; }}"
    );
    assert_eq!(run_on_every_backend("binding", &source), BACKENDS_BUILT);
}

#[test]
fn places_through_the_arena_a_callee_returned() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{ erg arena: Arena[64] = Arena[64](); erg back: Arena[64] = pass(held: dat arena); erg first = place(arena: ins back, value: Node {{ value: 20, }}); erg second = place(arena: ins back, value: Node {{ value: 22, }}); return first.value + second.value; }}"
    );
    assert_eq!(run_on_every_backend("returned", &source), BACKENDS_BUILT);
}

#[test]
fn places_in_a_nested_scope_that_gives_the_arena_away() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{ erg total: Int = 0; {{ erg arena: Arena[64] = Arena[64](); erg first = place(arena: ins arena, value: Node {{ value: 20, }}); erg second = place(arena: ins arena, value: Node {{ value: 22, }}); total = first.value + second.value; take(held: dat arena); }} return total; }}"
    );
    assert_eq!(run_on_every_backend("nested", &source), BACKENDS_BUILT);
}

#[test]
fn places_through_an_arena_binding_after_it_is_reassigned() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{ erg arena: Arena[64] = Arena[64](); arena = Arena[64](); erg first = place(arena: ins arena, value: Node {{ value: 20, }}); erg second = place(arena: ins arena, value: Node {{ value: 22, }}); return first.value + second.value; }}"
    );
    assert_eq!(run_on_every_backend("reassigned", &source), BACKENDS_BUILT);
}

#[test]
fn places_into_an_arena_a_callee_borrowed_with_ins() {
    let source = format!(
        "{PRELUDE}verb fill(ins held: Arena[64]) -> Int {{ erg first = place(arena: ins held, value: Node {{ value: 20, }}); erg second = place(arena: ins held, value: Node {{ value: 22, }}); return first.value + second.value; }} verb main() -> Int {{ erg arena: Arena[64] = Arena[64](); return fill(held: ins arena); }}"
    );
    assert_eq!(run_on_every_backend("ins-parameter", &source), BACKENDS_BUILT);
}
