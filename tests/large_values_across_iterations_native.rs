//! A large value that a loop body builds keeps its own storage when the next iteration builds
//! the next one (ADR-0052, REQ-CG-0023, REQ-CG-0026). A call result of 64 KiB or more lived in the
//! caller's return slot, which the call overwrote on the next iteration, so an owner that took the
//! previous value read the new one (bug #244). A large enum lived in its constructor's frame slot
//! and the loop header did not copy it, because its size was taken for a heap block of its own
//! (bug #237). Each program prints what it reads, on every back end that is built in, natively and
//! under valgrind when it is installed.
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

/// A number no other call in this test process has used, so tests that run in parallel never
/// share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// Builds `source` on every back end that is built in, runs it and checks that it prints
/// `expected` and exits with 0. When valgrind is installed the program runs under it as well,
/// which exits with 99 on a definite leak or an invalid or uninitialised access; without it the
/// test says that the valgrind run did not happen.
fn assert_clean_run(label: &str, source: &str, expected: &str) {
    let valgrind = valgrind_installed();
    if !valgrind {
        eprintln!("NOT RUN under valgrind: valgrind is not installed");
    }
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-large-iterations-{label}-{backend}-{}", unique_suffix()));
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
        let native = Command::new(&binary).output().expect("run the program");
        assert_eq!(String::from_utf8_lossy(&native.stdout), expected, "{label} on {backend}");
        assert_eq!(native.status.code(), Some(0), "{label} on {backend}");
        if valgrind {
            assert_valgrind_clean(label, backend, &binary, expected);
        }
        let _ = fs::remove_file(&binary);
        ran += 1;
    }
    assert!(ran > 0, "no back end ran");
}

fn assert_valgrind_clean(label: &str, backend: &str, binary: &std::path::Path, expected: &str) {
    let output = Command::new("valgrind")
        .args([
            "--error-exitcode=99",
            "--leak-check=full",
            "--errors-for-leak-kinds=definite",
            "--track-origins=yes",
        ])
        .arg(binary)
        .output()
        .expect("start valgrind");
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{label} on {backend}");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{label} on {backend}: valgrind reports an error: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A large struct, a generic one, an enum with a large payload, and verbs that return them.
const TYPES: &str = "struct L { a: Int, pad: Array[u8, 70000], }\n\
     struct G[T] { a: T, pad: Array[u8, 70000], }\n\
     enum E { A(L), B(Int), }\n\
     verb make(erg n: Int) -> L { return L { a: n, pad: Array[u8, 70000](), }; }\n\
     verb make_g(erg n: Int) -> G[Int] { return G[Int] { a: n, pad: Array[u8, 70000](), }; }\n\
     verb make_array(erg n: u8) -> Array[u8, 70000] { erg a: Array[u8, 70000] = \
     Array[u8, 70000](); a[0] = n; return a; }\n\
     verb make_e(erg n: Int) -> E { return E.A(make(n: n)); }\n\
     verb val(dat e: E) -> Int { return case e { E.A(l) => l.a, E.B(n) => n, }; }\n";

/// A program whose `main` runs `body`.
fn program(body: &str) -> String {
    format!("{TYPES}verb main() -> Int {{ {body} return 0; }}\n")
}

/// An owner that takes the value a call returned in the previous iteration keeps it when the call
/// runs again, for a struct, a generic struct and an array, on every loop form.
///
/// REQ-CG-0026, REQ-CG-0023, BUG-0244
#[test]
fn a_large_call_result_survives_the_next_iteration() {
    for (label, body, expected) in [
        (
            "struct",
            "erg x = make(n: 1); erg t: Int = 0; \
             for erg i in 0 .. 3 { erg y = x; x = make(n: i + 10); t += y.a; } \
             println(int: t); println(int: x.a);",
            "22\n12\n",
        ),
        (
            "generic",
            "erg x = make_g(n: 1); erg t: Int = 0; \
             for erg i in 0 .. 3 { erg y = x; x = make_g(n: i + 10); t += y.a; } \
             println(int: t); println(int: x.a);",
            "22\n12\n",
        ),
        (
            "array",
            "erg x = make_array(n: 1); erg t: Int = 0; \
             for erg i in 0 .. 3 { erg y = x; x = make_array(n: (i + 10) as u8); \
             t += y[0] as Int; } println(int: t); println(int: x[0] as Int);",
            "22\n12\n",
        ),
        (
            "carried",
            "erg x = make(n: 1); erg y = make(n: 0); \
             repeat erg i in 0 .. 3 { y = x; x = make(n: i + 10); } \
             println(int: y.a); println(int: x.a);",
            "11\n12\n",
        ),
        (
            "loop-break",
            "erg x = make(n: 1); erg t: Int = 0; erg n: Int = 0; \
             loop { erg y = x; x = make(n: n + 10); t += y.a; n += 1; if n > 2 { break; } } \
             println(int: t); println(int: x.a);",
            "22\n12\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// An enum whose payload makes it 64 KiB or more is copied at the loop header like a smaller
/// one: an owner that takes the previous iteration's value keeps it, for a declared enum built
/// in place or returned by a call, and for an `Option` and a `Result`.
///
/// REQ-CG-0023, BUG-0237
#[test]
fn a_large_enum_survives_the_next_iteration() {
    for (label, body, expected) in [
        (
            "enum-payload",
            "erg e = E.A(make(n: 1)); erg t: Int = 0; \
             for erg i in 0 .. 3 { erg f = e; e = E.A(make(n: i + 10)); t += val(e: dat f); } \
             println(int: t); println(int: val(e: dat e));",
            "22\n12\n",
        ),
        (
            "enum-small-variant",
            "erg e = E.B(1); erg t: Int = 0; \
             for erg i in 0 .. 3 { erg f = e; e = E.B(i + 10); t += val(e: dat f); } \
             println(int: t); println(int: val(e: dat e));",
            "22\n12\n",
        ),
        (
            "enum-call",
            "erg e = make_e(n: 1); erg t: Int = 0; \
             for erg i in 0 .. 3 { erg f = e; e = make_e(n: i + 10); t += val(e: dat f); } \
             println(int: t); println(int: val(e: dat e));",
            "22\n12\n",
        ),
        (
            "option",
            "erg o: Option[L] = Option[L].Some(make(n: 1)); erg t: Int = 0; \
             for erg i in 0 .. 3 { erg f = o; o = Option[L].Some(make(n: i + 10)); \
             t += case f { Option.Some(l) => l.a, Option.None => 0, }; } println(int: t);",
            "22\n",
        ),
        (
            "result",
            "erg r: Result[L, Int] = Ok(make(n: 1)); erg t: Int = 0; \
             for erg i in 0 .. 3 { erg f = r; r = Ok(make(n: i + 10)); \
             t += case f { Result.Ok(l) => l.a, Result.Err(e) => e, }; } println(int: t);",
            "22\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}
