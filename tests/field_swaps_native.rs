//! Moves of `erg` fields that rebuild their owner (ADR-0046, ADR-0132, bug #251). A literal
//! assigned to its owner that hands the owner's `erg` fields to each other (`x = P { p: x.q, q:
//! x.p, };`) swaps them, for a struct, an enum, a `Result` and a `Buffer`, and an owner whose
//! fields were moved out by earlier statements takes a whole new value by assignment, which
//! releases the fields it still owns. Each value is released exactly once: the drop contract of
//! `C` prints the value it releases. Each program prints what it reads, on every back end that is
//! built in, natively and under valgrind when it is installed.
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
            .join(format!("actus-field-swap-{label}-{backend}-{}", unique_suffix()));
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

/// The declarations of the programs: a value with a drop contract that prints its value, and
/// owners whose `erg` fields hold it, an enum, a `Result` and a `Buffer`.
const TYPES: &str = "struct C { value: Int, }\n\
     perform Drop for C { verb drop(ins self: C) { println(int: self.value); } }\n\
     enum E { A(Int), B(Int), }\n\
     struct PC { erg p: C, erg q: C, }\n\
     struct PE { erg p: E, erg q: E, }\n\
     struct PR { erg p: Result[Int, Int], erg q: Result[Int, Int], }\n\
     struct PB { erg p: Buffer, erg q: Buffer, }\n\
     struct H { erg h: PB, }\n\
     verb tag(abs e: E) -> Int { return case e { E.A(k) => k, E.B(k) => 100 + k, }; }\n\
     verb res(abs r: Result[Int, Int]) -> Int { \
     return case r { Result.Ok(k) => k, Result.Err(k) => 100 + k, }; }\n\
     verb len(abs b: Buffer) -> Int { return buffer_length(buffer: abs b); }\n\
     verb swap(dat x: PB) -> PB { x = PB { p: x.q, q: x.p, }; return x; }\n\
     verb make(erg ok: Bool) -> Result[Buffer, Int] { if ok { return Ok(Buffer[5]); } return Err(1); }\n\
     verb rebuild(erg ok: Bool) -> Result[Int, Int] { erg x = PB { p: Buffer[1], q: Buffer[2], }; \
     x = PB { p: x.q, q: make(ok: ok)?, }; return Ok(len(b: abs x.p) * 10 + len(b: abs x.q)); }\n\
     verb shown(erg ok: Bool) -> Int { erg r = rebuild(ok: ok); \
     return case r { Result.Ok(n) => n, Result.Err(e) => 0 - e, }; }\n";

/// A program whose `main` runs `body`.
fn program(body: &str) -> String {
    format!("{TYPES}verb main() -> Int {{ {body} return 0; }}\n")
}

/// A literal assigned to its owner swaps the owner's `erg` fields of every kind, in a loop, in a
/// `dat` parameter, in a field place, with one field new, and with a `?` in the literal, and
/// every value is released once.
///
/// REQ-OWN-0022, REQ-CLEAN-0019, REQ-CLEAN-0036, REQ-CG-0025, BUG-0251
#[test]
fn a_literal_swaps_the_erg_fields_of_its_owner() {
    for (label, body, expected) in [
        (
            "struct",
            "erg x = PC { p: C { value: 1, }, q: C { value: 2, }, }; \
             x = PC { p: x.q, q: x.p, }; println(int: x.p.value * 10 + x.q.value);",
            "21\n1\n2\n",
        ),
        (
            "enum",
            "erg x = PE { p: E.A(1), q: E.B(2), }; x = PE { p: x.q, q: x.p, }; \
             println(int: tag(e: abs x.p)); println(int: tag(e: abs x.q));",
            "102\n1\n",
        ),
        (
            "result",
            "erg x = PR { p: Ok(1), q: Err(2), }; x = PR { p: x.q, q: x.p, }; \
             println(int: res(r: abs x.p)); println(int: res(r: abs x.q));",
            "102\n1\n",
        ),
        (
            "buffer",
            "erg x = PB { p: Buffer[1], q: Buffer[2], }; x = PB { p: x.q, q: x.p, }; \
             println(int: len(b: abs x.p) * 10 + len(b: abs x.q));",
            "21\n",
        ),
        (
            "loop",
            "erg x = PB { p: Buffer[1], q: Buffer[2], }; \
             for erg i in 0 .. 3 { x = PB { p: x.q, q: x.p, }; } \
             println(int: len(b: abs x.p) * 10 + len(b: abs x.q));",
            "21\n",
        ),
        (
            "dat parameter",
            "erg y = swap(x: dat PB { p: Buffer[1], q: Buffer[2], }); \
             println(int: len(b: abs y.p) * 10 + len(b: abs y.q));",
            "21\n",
        ),
        (
            "field place",
            "erg y = H { h: PB { p: Buffer[1], q: Buffer[2], }, }; \
             y.h = PB { p: y.h.q, q: y.h.p, }; println(int: len(b: abs y.h.p) * 10 + len(b: abs y.h.q));",
            "21\n",
        ),
        (
            "one field new",
            "erg x = PC { p: C { value: 1, }, q: C { value: 2, }, }; \
             x = PC { p: x.q, q: C { value: 3, }, }; println(int: x.p.value * 10 + x.q.value);",
            "1\n23\n3\n2\n",
        ),
        ("try", "println(int: shown(ok: true)); println(int: shown(ok: false));", "25\n-1\n"),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// An owner whose `erg` fields were moved out by earlier statements takes a whole new value: the
/// assignment releases the fields it still owns, once, and the owner is whole again.
///
/// REQ-OWN-0049, REQ-CLEAN-0085, BUG-0251
#[test]
fn a_partly_moved_owner_takes_a_whole_value_and_releases_what_it_still_owns() {
    for (label, body, expected) in [
        (
            "swap through locals",
            "erg x = PC { p: C { value: 1, }, q: C { value: 2, }, }; erg a = x.q; erg b = x.p; \
             x = PC { p: a, q: b, }; println(int: x.p.value * 10 + x.q.value);",
            "21\n1\n2\n",
        ),
        (
            "one field moved",
            "erg x = PC { p: C { value: 1, }, q: C { value: 2, }, }; erg a = x.q; \
             x = PC { p: C { value: 3, }, q: a, }; println(int: x.p.value * 10 + x.q.value);",
            "1\n32\n2\n3\n",
        ),
        (
            "buffers",
            "erg x = PB { p: Buffer[1], q: Buffer[2], }; erg a = x.q; \
             x = PB { p: Buffer[3], q: a, }; println(int: len(b: abs x.p) * 10 + len(b: abs x.q));",
            "32\n",
        ),
        (
            "loop",
            "erg x = PC { p: C { value: 1, }, q: C { value: 2, }, }; \
             for erg i in 0 .. 2 { erg a = x.q; x = PC { p: C { value: 10 + i, }, q: a, }; } \
             println(int: x.p.value * 10 + x.q.value);",
            "1\n10\n112\n2\n11\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}
