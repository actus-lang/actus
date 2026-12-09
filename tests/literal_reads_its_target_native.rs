//! A struct literal assigned to an owner reads every field it names before any field of the owner
//! is written (ADR-0046, REQ-CG-0025). `x = P { a: x.b, b: x.a, };` gives `x` a new value made from
//! the value it held; the literal was written field by field into the owner's storage, so the
//! second field read the first one's new value and the program printed `2 2` (bug #245). A large
//! struct that owns a `Buffer` was released by the assignment before its fields were written into
//! the released block. Each program prints what it reads, on every back end that is built in,
//! natively and under valgrind when it is installed.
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
            .join(format!("actus-literal-target-{label}-{backend}-{}", unique_suffix()));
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

/// The declarations of the programs: a plain struct, one that nests another, a generic one,
/// one that owns a `Buffer`, a large one whose storage is a heap block of its own, and a large
/// one that also owns a `Buffer`.
const TYPES: &str = "struct P { a: Int, b: Int, }\n\
     struct I { b: Int, c: Int, }\n\
     struct N { a: Int, inner: I, }\n\
     struct G[T] { a: T, b: T, }\n\
     struct W { a: Int, n: Int, b: Buffer, }\n\
     struct L { a: Int, b: Int, pad: Array[u8, 70000], }\n\
     struct LB { a: Int, b: Buffer, pad: Array[u8, 70000], }\n\
     struct H { p: P, }\n\
     enum E { A(Int), B(Int), }\n\
     struct Q { e: E, n: Int, }\n\
     enum S { A(P), B, }\n";

/// A program whose `main` runs `body`.
fn program(body: &str) -> String {
    format!("{TYPES}verb main() -> Int {{ {body} return 0; }}\n")
}

/// A literal that reads fields of the owner it is assigned to reads all of them before any is
/// written, for every kind of struct, in a loop, and for a large struct that owns a `Buffer`,
/// whose old `Buffer` and old block are released once.
///
/// REQ-CG-0025, REQ-OWN-0026, REQ-CLEAN-0021, BUG-0245
#[test]
fn a_literal_that_reads_its_owner_reads_every_field_before_writing() {
    for (label, body, expected) in [
        (
            "swap",
            "erg x = P { a: 1, b: 2, }; x = P { a: x.b, b: x.a, }; \
             println(int: x.a); println(int: x.b);",
            "2\n1\n",
        ),
        (
            "nested",
            "erg x = N { a: 1, inner: I { b: 2, c: 3, }, }; \
             x = N { a: x.inner.b, inner: I { b: x.a, c: x.inner.c + x.a, }, }; \
             println(int: x.a); println(int: x.inner.b); println(int: x.inner.c);",
            "2\n1\n4\n",
        ),
        (
            "generic",
            "erg x = G[Int] { a: 1, b: 2, }; x = G[Int] { a: x.b, b: x.a, }; \
             println(int: x.a); println(int: x.b);",
            "2\n1\n",
        ),
        (
            "loop",
            "erg x = P { a: 1, b: 2, }; \
             for erg i in 0 .. 3 { x = P { a: x.b, b: x.a + i, }; } \
             println(int: x.a); println(int: x.b);",
            "3\n3\n",
        ),
        (
            "buffer",
            "erg x = W { a: 1, n: 2, b: Buffer[3], }; x = W { a: x.n, n: x.a, b: Buffer[5], }; \
             println(int: x.a); println(int: x.n); println(int: buffer_length(buffer: abs x.b));",
            "2\n1\n5\n",
        ),
        (
            "large",
            "erg x = L { a: 1, b: 2, pad: Array[u8, 70000](), }; \
             x = L { a: x.b, b: x.a, pad: Array[u8, 70000](), }; \
             println(int: x.a); println(int: x.b);",
            "2\n1\n",
        ),
        (
            "large-buffer",
            "erg x = LB { a: 1, b: Buffer[2], pad: Array[u8, 70000](), }; \
             x = LB { a: x.a + 1, b: Buffer[4], pad: Array[u8, 70000](), }; \
             println(int: x.a + buffer_length(buffer: abs x.b));",
            "6\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// A value built from an owner keeps what it read when the owner is assigned next: an `Option`
/// built from the owner's fields, an enum and a `Result` rebuilt from the value they held, an
/// enum field read in the literal, and a literal assigned to a field place that reads that place.
///
/// REQ-CG-0025, BUG-0245
#[test]
fn a_value_built_from_its_owner_keeps_what_it_read() {
    for (label, body, expected) in [
        (
            "option",
            "erg x = P { a: 1, b: 2, }; erg o: Option[P] = Option[P].None; \
             o = Option[P].Some(P { a: x.b, b: x.a, }); x = P { a: x.b, b: x.a, }; \
             println(int: case o { Option.Some(p) => p.a * 10 + p.b, Option.None => 0, }); \
             println(int: x.a * 10 + x.b);",
            "21\n21\n",
        ),
        (
            "enum-field",
            "erg x = Q { e: E.A(1), n: 2, }; \
             x = Q { e: E.B(x.n), n: case x.e { E.A(k) => k + 10, E.B(k) => k, }, }; \
             println(int: case x.e { E.A(k) => k, E.B(k) => 100 + k, }); println(int: x.n);",
            "102\n11\n",
        ),
        (
            "enum",
            "erg s = S.A(P { a: 1, b: 2, }); \
             s = case s { S.A(p) => S.A(P { a: p.b, b: p.a, }), S.B => S.B, }; \
             println(int: case s { S.A(p) => p.a * 10 + p.b, S.B => 0, });",
            "21\n",
        ),
        (
            "result",
            "erg x: Result[P, Int] = Ok(P { a: 1, b: 2, }); \
             x = case x { Result.Ok(p) => Ok(P { a: p.b, b: p.a, }), Result.Err(e) => Err(e), }; \
             println(int: case x { Result.Ok(p) => p.a * 10 + p.b, Result.Err(e) => e, });",
            "21\n",
        ),
        (
            "field-place",
            "erg h = H { p: P { a: 1, b: 2, }, }; h.p = P { a: h.p.b, b: h.p.a, }; \
             println(int: h.p.a); println(int: h.p.b);",
            "2\n1\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}
