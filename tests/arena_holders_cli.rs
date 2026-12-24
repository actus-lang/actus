//! A struct that holds an arena owns it (ADR-0130, bug #88). These tests drive
//! the CLI: programs that build a holder, place through it, hand it to a
//! callee and release it at every kind of exit run on every back end that is
//! built in, with the output of the drop contracts pinning the release order
//! and valgrind showing that nothing leaks and nothing is freed twice. The
//! rejected programs fail `check` with their diagnostic code and no internal
//! error.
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

fn check(label: &str, source: &str) -> Output {
    let input = std::env::temp_dir()
        .join(format!("actus-arena-holder-{label}-{}", unique_suffix()))
        .with_extension("act");
    fs::write(&input, source).expect("write fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", input.to_str().unwrap()])
        .output()
        .expect("start actus");
    let _ = fs::remove_file(input);
    output
}

/// What one run of a program printed and returned.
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
            .join(format!("actus-arena-holder-{label}-{backend}-{}", unique_suffix()));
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

/// A holder with an arena, a buffer and a tracked field. Its own drop contract
/// prints 100 and the tracked field prints its id, so a release shows as
/// `100`, then `7`: the contract first, then the fields in reverse order.
const PRELUDE: &str = "struct Node { value: Int, } struct Tracker { id: Int, } \
perform Drop for Tracker { verb drop(ins self: Tracker) { println(int: self.id); } } \
struct Hv { erg a: Arena[256], erg buf: Buffer, erg tag: Tracker, } \
perform Drop for Hv { verb drop(ins self: Hv) { println(int: 100); } } \
struct Link { erg h: Hv, } \
verb fill(dat h: Hv) -> Int { erg n = place(arena: ins h.a, value: Node { value: 20, }); \
erg m = place(arena: ins h.a, value: Node { value: 22, }); return n.value + m.value; } \
verb lend(ins h: Hv) -> Int { erg n = place(arena: ins h.a, value: Node { value: 42, }); return n.value; } ";
const BUILD: &str = "Hv { a: Arena[256](), buf: Buffer[8], tag: Tracker { id: 7, }, }";
const ONE_RELEASE: &str = "100\n7\n";

/// Each program returns 42 and prints what the release of its holders prints.
fn native_programs() -> Vec<(&'static str, String, String)> {
    let place_two = "erg n = place(arena: ins h.a, value: Node { value: 20, }); erg m = place(arena: ins h.a, value: Node { value: 22, }); ";
    vec![
        (
            "fresh-arena",
            format!("erg h = {BUILD}; {place_two} return n.value + m.value;"),
            ONE_RELEASE.to_owned(),
        ),
        (
            "moved-arena-binding",
            "erg arena: Arena[256] = Arena[256](); erg first = place(arena: ins arena, value: Node { value: 20, }); \
erg h = Hv { a: arena, buf: Buffer[8], tag: Tracker { id: 7, }, }; \
erg m = place(arena: ins h.a, value: Node { value: 22, }); return first.value + m.value;"
                .to_owned(),
            ONE_RELEASE.to_owned(),
        ),
        ("dat-to-a-callee", format!("erg h = {BUILD}; return fill(h: dat h);"), ONE_RELEASE.to_owned()),
        ("ins-loan", format!("erg h = {BUILD}; return lend(h: ins h);"), ONE_RELEASE.to_owned()),
        (
            "explicit-drop",
            format!(
                "erg h = {BUILD}; {place_two} erg total = n.value + m.value; drop(h); println(int: 8); return total;"
            ),
            "100\n7\n8\n".to_owned(),
        ),
        (
            "new-owner",
            format!(
                "erg h = {BUILD}; erg o = h; erg n = place(arena: ins o.a, value: Node {{ value: 42, }}); return n.value;"
            ),
            ONE_RELEASE.to_owned(),
        ),
        (
            "nested-holder",
            format!(
                "erg l = Link {{ h: {BUILD}, }}; erg n = place(arena: ins l.h.a, value: Node {{ value: 42, }}); return n.value;"
            ),
            ONE_RELEASE.to_owned(),
        ),
        (
            "early-return",
            "return pick(flag: true) + pick(flag: false);".to_owned(),
            format!("{ONE_RELEASE}{ONE_RELEASE}"),
        ),
        (
            "loop-break-continue",
            format!(
                "erg i: Int = 0; erg total: Int = 0; loop {{ erg h = {BUILD}; \
erg n = place(arena: ins h.a, value: Node {{ value: 10, }}); i = i + 1; if i == 2 {{ continue; }} \
total = total + n.value; if i == 5 {{ break; }} }} return total + 2;"
            ),
            ONE_RELEASE.repeat(5),
        ),
    ]
}

/// The program text of a native program: `pick` returns early on one path.
fn native_source(body: &str) -> String {
    format!(
        "{PRELUDE}verb pick(erg flag: Bool) -> Int {{ erg h = {BUILD}; \
erg n = place(arena: ins h.a, value: Node {{ value: 20, }}); if flag {{ return n.value; }} \
erg m = place(arena: ins h.a, value: Node {{ value: 22, }}); return m.value; }} \
verb main() -> Int {{ {body} }}"
    )
}

/// REQ-OWN-0042, REQ-CLEAN-0054
#[test]
fn a_holder_places_and_releases_once_at_every_exit_on_every_backend() {
    let mut ran = 0;
    for (label, body, expected) in native_programs() {
        for run in run_on_every_backend(label, &native_source(&body), false) {
            assert_eq!(run.code, 42, "{label} on {}", run.backend);
            assert_eq!(run.stdout, expected, "{label} on {}", run.backend);
            ran += 1;
        }
    }
    assert_eq!(ran, native_programs().len() * BACKENDS_BUILT);
}

/// REQ-CLEAN-0054
#[test]
fn a_holder_has_no_leak_and_no_double_free_under_valgrind() {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    for (label, body, _) in native_programs() {
        // The drop contracts stay, without their output: a program that prints
        // leaves the standard output buffer allocated, which valgrind lists as
        // still reachable.
        let source = native_source(&body)
            .replace("println(int: self.id);", "")
            .replace("println(int: 100);", "")
            .replace("println(int: 8);", "");
        for run in run_on_every_backend(label, &source, true) {
            assert_eq!(
                run.code, 42,
                "{label} on {}: valgrind reported an error or a leak",
                run.backend
            );
        }
    }
}

const REJECT_PRELUDE: &str = "struct Node { value: Int, } struct Hv { erg a: Arena[128], } \
struct Look { erg a: Arena[128], abs seen: Node, } \
struct Seer { erg a: Arena[128], erg seen: Option[abs Node], } verb take(dat h: Hv) {} ";

/// REQ-OWN-0042
#[test]
fn check_accepts_the_programs_of_bug_88() {
    for (label, body) in [
        (
            "drop-a-holder-of-a-moved-arena",
            "erg arena: Arena[64] = Arena[64](); erg h = Hv { a: arena, }; drop(h);",
        ),
        (
            "place-through-a-holder",
            "erg h = Hv { a: Arena[64](), }; erg n = place(arena: ins h.a, value: Node { value: 1, }); println(int: n.value);",
        ),
    ] {
        let source = format!(
            "struct Node {{ value: Int, }} struct Hv {{ erg a: Arena[64], }} verb main() {{ {body} }}"
        );
        let output = check(label, &source);
        assert!(output.status.success(), "{label}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

/// REQ-VIEW-0041, REQ-VIEW-0042, REQ-OWN-0044, REQ-DIAG-0006
#[test]
fn check_rejects_the_misuse_of_a_holder_with_its_code_and_no_internal_error() {
    let placed = "erg h = Hv { a: Arena[128](), }; erg n = place(arena: ins h.a, value: Node { value: 1, }); ";
    for (label, body, code) in [
        ("drop-with-a-live-view", format!("{placed}abs v = ref n; drop(h); println(int: v.value);"), "E1079"),
        ("dat-with-a-live-view", format!("{placed}abs v = ref n; take(h: dat h); println(int: v.value);"), "E1079"),
        ("rebind-with-a-live-view", format!("{placed}abs v = ref n; erg o = h; println(int: v.value);"), "E1079"),
        ("read-after-drop", format!("{placed}drop(h); println(int: n.value);"), "E1079"),
        ("read-after-dat", format!("{placed}take(h: dat h); println(int: n.value);"), "E1079"),
        (
            "arena-moved-with-a-live-view",
            "erg arena: Arena[128] = Arena[128](); erg first = place(arena: ins arena, value: Node { value: 1, }); abs v = ref first; erg h = Hv { a: arena, }; println(int: v.value);".to_owned(),
            "E1079",
        ),
        (
            "self-reference-in-a-literal",
            "erg arena: Arena[128] = Arena[128](); erg n = place(arena: ins arena, value: Node { value: 1, }); erg h = Look { seen: n, a: arena, };".to_owned(),
            "E1149",
        ),
        (
            "self-reference-by-assignment",
            "erg h = Seer { a: Arena[128](), seen: Option[abs Node].None, }; erg n = place(arena: ins h.a, value: Node { value: 1, }); h.seen = Option[abs Node].Some(n);".to_owned(),
            "E1149",
        ),
    ] {
        let output = check(label, &format!("{REJECT_PRELUDE}verb main() {{ {body} }}"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{label}: must be rejected");
        assert!(stderr.contains(code), "{label}: {stderr}");
        assert!(!stderr.contains("internal"), "{label}: {stderr}");
    }
}

/// REQ-TYPE-0011, REQ-COPY-0026
#[test]
fn check_rejects_an_arena_field_that_is_not_erg_and_keeps_e1146_for_meta_copy() {
    for (label, source, code) in [
        ("no-role", "struct Bad { a: Arena[64], } verb main() {}", "E1148"),
        ("abs", "struct Bad { abs a: Arena[64], } verb main() {}", "E1148"),
        ("meta-copy", "meta copy struct Bad { erg a: Arena[64], } verb main() {}", "E1146"),
    ] {
        let output = check(label, source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{label}: must be rejected");
        assert!(stderr.contains(code), "{label}: {stderr}");
        assert!(!stderr.contains("internal"), "{label}: {stderr}");
    }
}
