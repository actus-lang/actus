//! An assignment gives a participant a new value; it never changes the value that another owner
//! holds (ADR-0046, REQ-CG-0024). After `erg y = x;` the participant `x` is moved and `y` owns the
//! value, and a move of a struct shares its storage instead of copying it. A struct literal
//! assigned to `x` was written field by field into that storage, so `y` saw the new value, and a
//! large struct whose storage was a heap block was released twice, or written after `drop(x)`
//! released it (bug #235). Each program prints what it reads, on every back end that is built in,
//! natively and under valgrind when it is installed, so a wrong value, a read or write of freed
//! memory, a leak and a double release all fail.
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
            .join(format!("actus-moved-owner-{label}-{backend}-{}", unique_suffix()));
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

/// The declarations of the programs: a plain struct, a generic one, one that owns a `Buffer`,
/// a large one whose storage is a heap block of its own, and holders that a `P` moves into.
const TYPES: &str = "struct P { a: Int, }\n\
     struct G[T] { v: T, }\n\
     struct W { a: Int, b: Buffer, }\n\
     struct L { a: Int, pad: Array[u8, 70000], }\n\
     struct H { p: P, }\n\
     enum S { A(P), B, }\n\
     verb keep(dat p: P) -> P { return p; }\n\
     verb make(erg n: Int) -> P { return P { a: n, }; }\n";

/// A program whose `main` runs `body`.
fn program(body: &str) -> String {
    format!("{TYPES}verb main() -> Int {{ {body} return 0; }}\n")
}

/// A struct literal assigned to a moved owner of every kind of struct leaves the value the owner
/// moved unchanged, and its new owner releases it once. A second literal assigned while the owner
/// holds its value replaces that value in place.
///
/// REQ-CG-0024, REQ-OWN-0024, REQ-OWN-0026, REQ-OWN-0049, REQ-CLEAN-0021, REQ-CLEAN-0055, BUG-0235
#[test]
fn a_literal_assigned_after_a_move_leaves_the_moved_value_unchanged() {
    for (label, body, expected) in [
        (
            "plain",
            "erg x = P { a: 1, }; erg y = x; x = P { a: 2, }; println(int: y.a); \
             println(int: x.a); x = P { a: 3, }; println(int: x.a);",
            "1\n2\n3\n",
        ),
        (
            "generic",
            "erg x = G[Int] { v: 1, }; erg y = x; x = G[Int] { v: 2, }; println(int: y.v); \
             println(int: x.v); x = G[Int] { v: 3, }; println(int: x.v);",
            "1\n2\n3\n",
        ),
        (
            "buffer",
            "erg x = W { a: 1, b: Buffer[8], }; erg y = x; x = W { a: 2, b: Buffer[16], }; \
             println(int: y.a * 100 + buffer_length(buffer: abs y.b)); \
             println(int: x.a * 100 + buffer_length(buffer: abs x.b)); \
             x = W { a: 3, b: Buffer[4], }; \
             println(int: x.a * 100 + buffer_length(buffer: abs x.b));",
            "108\n216\n304\n",
        ),
        (
            "large",
            "erg x = L { a: 1, pad: Array[u8, 70000](), }; erg y = x; \
             x = L { a: 2, pad: Array[u8, 70000](), }; println(int: y.a); println(int: x.a); \
             x = L { a: 3, pad: Array[u8, 70000](), }; println(int: x.a);",
            "1\n2\n3\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// Wherever the value of `x` moved to (another binding that is then assigned, a field, a struct
/// literal, an `Option`, a `Result`, an enum payload, an array element, a `dat` parameter that
/// returns it, or a `dat` parameter assigned in the callee), the literal assigned to `x`
/// afterwards does not reach it. Values assigned from a call, another binding, an `if` value and
/// a `case` value are new values too.
///
/// REQ-CG-0024, REQ-OWN-0024, REQ-OWN-0025, REQ-OWN-0049, BUG-0235
#[test]
fn a_literal_assigned_after_a_move_does_not_reach_the_new_owner() {
    for (label, body, expected) in [
        (
            "both-assigned",
            "erg x = P { a: 1, }; erg y = x; x = P { a: 2, }; y = P { a: 5, }; \
             println(int: y.a); println(int: x.a);",
            "5\n2\n",
        ),
        (
            "twice",
            "erg x = P { a: 1, }; erg y = x; x = P { a: 2, }; erg z = x; x = P { a: 3, }; \
             println(int: y.a); println(int: z.a); println(int: x.a);",
            "1\n2\n3\n",
        ),
        (
            "field",
            "erg x = P { a: 1, }; erg h = H { p: P { a: 0, }, }; h.p = x; x = P { a: 2, }; \
             println(int: h.p.a); println(int: x.a);",
            "1\n2\n",
        ),
        (
            "literal-field",
            "erg x = P { a: 1, }; erg h = H { p: x, }; x = P { a: 2, }; \
             println(int: h.p.a); println(int: x.a);",
            "1\n2\n",
        ),
        (
            "option",
            "erg x = P { a: 1, }; erg o = Option[P].Some(x); x = P { a: 2, }; \
             println(int: case o { Option.Some(p) => p.a, Option.None => 0, }); \
             println(int: x.a);",
            "1\n2\n",
        ),
        (
            "result",
            "erg x = P { a: 1, }; erg r: Result[P, Int] = Ok(x); x = P { a: 2, }; \
             println(int: case r { Result.Ok(p) => p.a, Result.Err(e) => e, }); \
             println(int: x.a);",
            "1\n2\n",
        ),
        (
            "enum",
            "erg x = P { a: 1, }; erg s = S.A(x); x = P { a: 2, }; \
             println(int: case s { S.A(p) => p.a, S.B => 0, }); println(int: x.a);",
            "1\n2\n",
        ),
        (
            "array",
            "erg x = P { a: 1, }; erg e: Array[P, 2] = Array[P, 2](); e[0] = x; \
             x = P { a: 2, }; println(int: e[0].a); println(int: x.a);",
            "1\n2\n",
        ),
        (
            "dat-returned",
            "erg x = P { a: 1, }; erg y = keep(p: dat x); x = P { a: 2, }; \
             println(int: y.a); println(int: x.a);",
            "1\n2\n",
        ),
        (
            "from-call",
            "erg x = P { a: 1, }; erg y = x; x = make(n: 2); println(int: y.a); \
             println(int: x.a);",
            "1\n2\n",
        ),
        (
            "from-binding",
            "erg x = P { a: 1, }; erg y = x; erg z = P { a: 2, }; x = z; println(int: y.a); \
             println(int: x.a);",
            "1\n2\n",
        ),
        (
            "from-if",
            "erg c: Int = 1; erg x = P { a: 1, }; erg y = x; \
             x = if c > 0 { P { a: 2, } } else { P { a: 3, } }; println(int: y.a); \
             println(int: x.a);",
            "1\n2\n",
        ),
        (
            "from-case",
            "erg c: Int = 1; erg x = P { a: 1, }; erg y = x; \
             x = case c { 1 => P { a: 2, }, _ => P { a: 3, }, }; println(int: y.a); \
             println(int: x.a);",
            "1\n2\n",
        ),
        (
            "in-branch",
            "erg c: Int = 1; erg x = P { a: 1, }; erg y = P { a: 0, }; \
             if c > 0 { y = x; x = P { a: 2, }; } else { x = P { a: 3, }; } \
             println(int: y.a); println(int: x.a);",
            "1\n2\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// A `dat` parameter whose value the callee moved, then assigned a literal, keeps the moved
/// value apart from the new one.
///
/// REQ-CG-0024, REQ-OWN-0025, REQ-OWN-0049, BUG-0235
#[test]
fn a_dat_parameter_assigned_after_a_move_keeps_the_moved_value() {
    let source = format!(
        "{TYPES}verb f(dat p: P) -> Int {{ erg q = p; p = P {{ a: 9, }}; \
         return q.a * 10 + p.a; }}\n\
         verb main() -> Int {{ erg x = P {{ a: 1, }}; println(int: f(p: dat x)); return 0; }}\n"
    );
    assert_clean_run("dat-parameter", &source, "19\n");
}

/// A literal assigned to an owner whose value was dropped is built in storage of its own: a
/// large struct's heap block was released by the drop and is never written again.
///
/// REQ-CG-0024, REQ-OWN-0049, REQ-CLEAN-0055, BUG-0235
#[test]
fn a_literal_assigned_after_a_drop_is_built_in_storage_of_its_own() {
    for (label, body, expected) in [
        (
            "buffer",
            "erg x = W { a: 1, b: Buffer[8], }; drop(x); x = W { a: 2, b: Buffer[16], }; \
             println(int: x.a * 100 + buffer_length(buffer: abs x.b));",
            "216\n",
        ),
        (
            "large",
            "erg x = L { a: 1, pad: Array[u8, 70000](), }; drop(x); \
             x = L { a: 2, pad: Array[u8, 70000](), }; println(int: x.a);",
            "2\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// Inside a loop, an owner that takes the value of `x` before `x` is assigned a literal keeps
/// that value, whether it is carried to the next iteration or declared in the body, on every loop
/// form, together with the loop header's copy of the carried values.
///
/// REQ-CG-0024, REQ-CG-0023, REQ-OWN-0049, BUG-0235
#[test]
fn a_literal_assigned_after_a_move_in_a_loop_leaves_the_moved_value_unchanged() {
    for (label, body, expected) in [
        (
            "carried",
            "erg x = P { a: 1, }; erg y = P { a: 0, }; \
             for erg i in 0 .. 3 { y = x; x = P { a: i + 10, }; } \
             println(int: y.a); println(int: x.a);",
            "11\n12\n",
        ),
        (
            "body-owner",
            "erg x = P { a: 1, }; erg t: Int = 0; \
             for erg i in 0 .. 3 { erg y = x; x = P { a: i + 10, }; t += y.a; } \
             println(int: t); println(int: x.a);",
            "22\n12\n",
        ),
        (
            "loop-break",
            "erg x = P { a: 1, }; erg y = P { a: 0, }; erg n: Int = 0; \
             loop { y = x; x = P { a: n + 20, }; n += 1; if n > 2 { break; } } \
             println(int: y.a); println(int: x.a);",
            "21\n22\n",
        ),
        (
            "buffer",
            "erg x = W { a: 1, b: Buffer[2], }; erg y = W { a: 0, b: Buffer[1], }; \
             for erg i in 0 .. 3 { y = x; x = W { a: i + 10, b: Buffer[4], }; } \
             println(int: y.a); println(int: x.a);",
            "11\n12\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}
