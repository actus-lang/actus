//! An arena that a verb creates stays in that verb (ADR-0030, bug #143). The
//! accepted programs hand an arena the caller owns back and forth and run on
//! every back end that is built in, under valgrind where it is installed; the
//! rejected programs, which used to compile into a result that referred into a
//! released frame, now stop at `check` with `E1077` and no internal error.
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

const BACKENDS_BUILT: usize =
    cfg!(feature = "llvm") as usize + cfg!(feature = "cranelift") as usize;

const PRELUDE: &str = "struct Node { value: Int, } struct Hv { erg a: Arena[64], } \
verb give(erg a: Arena[64]) -> Arena[64] { return a; } \
verb hand_back(dat held: Arena[64]) -> Arena[64] { return held; } \
verb give_holder(erg h: Hv) -> Hv { return h; } \
verb hand_holder(dat h: Hv) -> Hv { return h; } \
verb replace(ins a: Arena[64]) { a = Arena[64](); } ";

fn check(label: &str, source: &str) -> Output {
    let input = std::env::temp_dir()
        .join(format!("actus-local-arena-{label}-{}", unique_suffix()))
        .with_extension("act");
    fs::write(&input, source).expect("write fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", input.to_str().unwrap()])
        .output()
        .expect("start actus");
    let _ = fs::remove_file(input);
    output
}

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// Builds `source` on every back end, runs it (under valgrind when
/// `valgrind` is true) and returns the exit code of each run.
fn run_on_every_backend(label: &str, source: &str, valgrind: bool) -> Vec<(&'static str, i32)> {
    let mut runs = Vec::new();
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-local-arena-{label}-{backend}-{}", unique_suffix()));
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
        runs.push((backend, output.status.code().unwrap_or(-1)));
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(binary);
    }
    runs
}

/// Programs that return 42 and keep every arena in the storage of the verb
/// that owns it.
fn accepted_programs() -> Vec<(&'static str, String)> {
    let places = "erg x = place(arena: ins b, value: Node { value: 20, }); \
        erg y = place(arena: ins b, value: Node { value: 22, }); return x.value + y.value;";
    let holder_places = "erg x = place(arena: ins g.a, value: Node { value: 20, }); \
        erg y = place(arena: ins g.a, value: Node { value: 22, }); return x.value + y.value;";
    let bodies = [
        ("erg-arena-parameter", format!("erg r = Arena[64](); erg b = give(a: erg r); {places}")),
        (
            "dat-arena-parameter",
            format!("erg r = Arena[64](); erg b = hand_back(held: dat r); {places}"),
        ),
        (
            "erg-holder-parameter",
            format!(
                "erg h = Hv {{ a: Arena[64](), }}; erg g = give_holder(h: erg h); {holder_places}"
            ),
        ),
        (
            "dat-holder-parameter",
            format!(
                "erg h = Hv {{ a: Arena[64](), }}; erg g = hand_holder(h: dat h); {holder_places}"
            ),
        ),
        (
            "ins-arena-replaced",
            "erg b = Arena[64](); erg first = place(arena: ins b, value: Node { value: 1, }); \
             replace(a: ins b); erg x = place(arena: ins b, value: Node { value: 20, }); \
             erg y = place(arena: ins b, value: Node { value: 22, }); return x.value + y.value;"
                .to_owned(),
        ),
        (
            "local-holder-field-replaced",
            format!("erg g = Hv {{ a: Arena[64](), }}; g.a = Arena[64](); {holder_places}"),
        ),
    ];
    bodies
        .into_iter()
        .map(|(label, body)| (label, format!("{PRELUDE}verb main() -> Int {{ {body} }}")))
        .collect()
}

/// REQ-OWN-0002, BUG-0143
#[test]
fn an_arena_the_caller_owns_comes_back_whole_on_every_backend() {
    let mut ran = 0;
    for (label, source) in accepted_programs() {
        let output = check(label, &source);
        assert!(output.status.success(), "{label}: {}", String::from_utf8_lossy(&output.stderr));
        for (backend, code) in run_on_every_backend(label, &source, false) {
            assert_eq!(code, 42, "{label} on {backend}");
            ran += 1;
        }
    }
    assert_eq!(ran, accepted_programs().len() * BACKENDS_BUILT);
}

/// REQ-OWN-0002, BUG-0143
#[test]
fn an_arena_the_caller_owns_comes_back_whole_under_valgrind() {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    for (label, source) in accepted_programs() {
        for (backend, code) in run_on_every_backend(label, &source, true) {
            assert_eq!(code, 42, "{label} on {backend}: valgrind reported an error or a leak");
        }
    }
}

/// Programs that return a local arena, or store one into the caller's place.
fn rejected_programs() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "bug-143",
            "verb make_arena() -> Arena[64] { return Arena[64](); } \
             verb make() -> Hv { return Hv { a: Arena[64](), }; } \
             verb main() -> Int { erg r = make_arena(); erg m = place(arena: ins r, value: Node { value: 5, }); \
             erg h = make(); erg n = place(arena: ins h.a, value: Node { value: 7, }); return m.value + n.value; }",
            "arena `Arena[64]()` is local to this verb, and cannot be returned",
        ),
        (
            "holder-literal",
            "verb make() -> Hv { return Hv { a: Arena[64](), }; } verb main() {}",
            "`Hv { .. }` holds arena `Arena[64]()`, which is local to this verb",
        ),
        (
            "bound-arena",
            "verb make() -> Arena[64] { erg a = Arena[64](); return a; } verb main() {}",
            "arena `a` is local to this verb, and cannot be returned",
        ),
        (
            "payload",
            "verb make() -> Option[Hv] { return Option[Hv].Some(Hv { a: Arena[64](), }); } verb main() {}",
            "which is local to this verb, and cannot be returned",
        ),
        (
            "ins-holder-field",
            "verb f(ins h: Hv) { h.a = Arena[64](); } verb main() {}",
            "cannot be stored into `h.a`, which the caller owns",
        ),
    ]
}

/// REQ-OWN-0001, BUG-0143
#[test]
fn check_rejects_a_local_arena_that_leaves_its_verb() {
    for (label, body, message) in rejected_programs() {
        let source = format!("{PRELUDE}{body}");
        let output = check(label, &source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{label} must be rejected");
        assert!(stderr.contains("E1077"), "{label}: {stderr}");
        assert!(stderr.contains(message), "{label}: {stderr}");
        assert!(!stderr.contains("internal"), "{label}: {stderr}");
        assert!(!stderr.contains("panicked"), "{label}: {stderr}");
    }
}
