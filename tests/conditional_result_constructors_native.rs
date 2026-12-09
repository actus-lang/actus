//! A contextual `Ok(x)` or `Err(e)` is built at the `Result` type that its place expects
//! (REQ-TYPE-0015, REQ-CG-0015). The arms of an `if` value never received that type, so an
//! `Ok` or `Err` that an arm yields reached code generation as a call of a verb named `Ok` and
//! failed with the internal error "unit call `Ok` cannot produce a value", on both back ends and
//! at every payload width (bug #224). The same held for a value assigned to a binding and for a
//! `return` in an `else if` statement. Each program prints the value the caller receives, on
//! every back end that is built in, under valgrind when it is installed, so a wrong value, a
//! read of uninitialised memory, a leak and a double release of an owned payload all fail.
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

/// Builds `source` on every back end that is built in and runs it under valgrind, which exits
/// with 99 on a definite leak or an invalid or uninitialised access, and checks that it prints
/// `expected` and exits with 0. Without valgrind the test reports that it did not run.
fn assert_clean_run(label: &str, source: &str, expected: &str) {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-conditional-result-{label}-{backend}-{}", unique_suffix()));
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
        let output = Command::new("valgrind")
            .args([
                "--error-exitcode=99",
                "--leak-check=full",
                "--errors-for-leak-kinds=definite",
                "--track-origins=yes",
            ])
            .arg(&binary)
            .output()
            .expect("start valgrind");
        let _ = fs::remove_file(&binary);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(stdout, expected, "{label} on {backend}");
        assert_eq!(
            output.status.code(),
            Some(0),
            "{label} on {backend}: valgrind reports an error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        ran += 1;
    }
    assert!(ran > 0, "no back end ran");
}

/// A program whose `pick(c)` returns a `Result[OK, ERR]`, built by `BODY`; `main` prints what
/// `pick(c: true)` and `pick(c: false)` return: the error itself, or 100 plus the value.
const PROGRAM: &str = "verb show(dat r: Result[OK, ERR]) { \
     println(int: case r { Result.Ok(n) => 100 + (n as Int), Result.Err(e) => e as Int, }); } \
     verb pick(erg c: Bool) -> Result[OK, ERR] { erg d = !c; BODY } \
     verb main() -> Int { show(r: dat pick(c: true)); show(r: dat pick(c: false)); return 0; }\n";

fn program(ok: &str, error: &str, body: &str) -> String {
    PROGRAM.replace("OK", ok).replace("ERR", error).replace("BODY", body)
}

/// An `if` value that `return` hands back builds its `Ok` and its `Err` at the verb's own
/// `Result`, for payloads of every width.
///
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0224
#[test]
fn an_if_value_that_a_verb_returns_builds_its_ok_and_err() {
    let body = "return if c { Ok(5) } else { Err(2) };";
    for (ok, error) in [("Int", "Int"), ("i64", "u8"), ("u8", "i64"), ("i16", "i32")] {
        let label = format!("return-{ok}-{error}");
        assert_clean_run(&label, &program(ok, error, body), "105\n2\n");
    }
}

/// An `if` value that an owner receives, a nested `if` value, an `else if` chain and an arm
/// with statements before its value build the `Ok` or `Err` of the arm that ran.
///
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0224
#[test]
fn every_arm_of_an_if_value_builds_its_ok_and_err() {
    for (label, body, expected) in [
        (
            "owner",
            "erg x: Result[Int, Int] = if c { Ok(5) } else { Err(2) }; return x;",
            "105\n2\n",
        ),
        (
            "nested",
            "erg x: Result[Int, Int] = if d { if c { Ok(7) } else { Err(2) } } else { Ok(5) }; \
             return x;",
            "105\n2\n",
        ),
        (
            "nested-return",
            "return if d { if c { Ok(7) } else { Err(3) } } else { Ok(6) };",
            "106\n3\n",
        ),
        ("else-if", "return if c { Ok(5) } else if d { Err(2) } else { Ok(7) };", "105\n2\n"),
        ("arm-statements", "return if c { erg y = 4; Ok(y + 1) } else { Err(2) };", "105\n2\n"),
    ] {
        assert_clean_run(label, &program("Int", "Int", body), expected);
    }
}

/// The owned payload of an `Ok` that an arm yields moves into the `Result` once: it is neither
/// leaked nor released twice.
///
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0224
#[test]
fn an_owned_payload_in_an_if_value_moves_once() {
    let source = "verb show(dat r: Result[Buffer, Int]) { \
         println(int: case r { Result.Ok(b) => 100 + buffer_length(buffer: abs b), \
         Result.Err(e) => e, }); } \
         verb pick(erg c: Bool) -> Result[Buffer, Int] { \
         return if c { Ok(Buffer[3]) } else { Err(2) }; } \
         verb main() -> Int { show(r: dat pick(c: true)); show(r: dat pick(c: false)); return 0; }\n";
    assert_clean_run("buffer", source, "103\n2\n");
}

/// A value assigned to a binding, plain or as an `if` value, is built at the binding's type.
///
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0224
#[test]
fn an_assigned_ok_or_err_is_built_at_the_type_of_its_binding() {
    for (label, assignment) in [
        ("assign", "x = Ok(5); if d { x = Err(2); }"),
        ("assign-if", "x = if c { Ok(5) } else { Err(2) };"),
    ] {
        let body = format!("erg x: Result[Int, Int] = Err(0); {assignment} return x;");
        assert_clean_run(label, &program("Int", "Int", &body), "105\n2\n");
    }
}

/// A `return` in the arm of an `else if` statement builds its `Ok` or `Err` at the verb's own
/// `Result`.
///
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0224
#[test]
fn a_return_in_an_else_if_statement_builds_its_ok_and_err() {
    let body = "if d { return Err(2); } else if c { return Ok(5); } return Err(9);";
    assert_clean_run("else-if-statement", &program("Int", "Int", body), "105\n2\n");
}

/// The program of bug #225: `pick` returns a `Result[i64, Int]`, and the owner `x` of a narrower
/// `Result[u8, Int]` receives `VALUE`, whose arm may return from the verb.
fn returning_arm_program(value: &str) -> String {
    let body = format!(
        "erg x: Result[u8, Int] = {value}; \
         return case x {{ Result.Ok(n) => Ok(n as i64), Result.Err(e) => Err(e), }};"
    );
    program("i64", "Int", &body)
}

/// A `return` in a block arm of a `case` value returns from the verb, so its `Ok` or `Err` is
/// built at the verb's own `Result`, not at the type of the `case`; the other arm's value
/// reaches the owner. Nested in another `case` value and in an `if` value as well.
///
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0225
#[test]
fn a_return_in_a_case_value_arm_returns_from_the_verb() {
    for (label, value, expected) in [
        ("case-ok", "case c { true => { return Ok(7); }, false => Ok(3), }", "107\n103\n"),
        (
            "case-err",
            "case c { true => { erg y = 4; return Err(y); }, false => Ok(3), }",
            "4\n103\n",
        ),
        (
            "case-nested",
            "case d { false => case c { true => { return Ok(7); }, false => Ok(1), }, \
             true => Ok(3), }",
            "107\n103\n",
        ),
        (
            "case-in-if",
            "if d { Ok(3) } else { erg y: Result[u8, Int] = \
             case c { true => { return Ok(7); }, false => Ok(1), }; y }",
            "107\n103\n",
        ),
    ] {
        assert_clean_run(label, &returning_arm_program(value), expected);
    }
}

/// A `return` in an arm of a `case` value that an unannotated owner receives, and of one that is
/// assigned, builds its `Ok` at the verb's own `Result`.
///
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0225
#[test]
fn a_return_in_a_case_value_arm_of_any_place_returns_from_the_verb() {
    for (label, body) in [
        (
            "case-unannotated",
            "erg x = case c { true => { return Ok(7); }, false => 3, }; return Ok(x as i64);",
        ),
        (
            "case-assigned",
            "erg x: Result[u8, Int] = Ok(0); \
             x = case c { true => { return Ok(7); }, false => Ok(3), }; \
             return case x { Result.Ok(n) => Ok(n as i64), Result.Err(e) => Err(e), };",
        ),
    ] {
        assert_clean_run(label, &program("i64", "Int", body), "107\n103\n");
    }
}

/// An arm of an `if` value that ends with `return` hands no value to the `if`: it returns from
/// the verb, and the other arm's value reaches the place. As the then arm or an arm in the middle
/// of an `else if` chain, after statements of its own, nested in another arm, and with the `if`
/// in an owner, an assignment and an operand.
///
/// REQ-CG-0009, REQ-CG-0011, BUG-0226
#[test]
fn an_if_value_arm_that_returns_hands_no_value() {
    for (label, body) in [
        (
            "then-returns",
            "erg x: Result[u8, Int] = if c { return Ok(7); } else { Ok(3) }; \
             return case x { Result.Ok(n) => Ok(n as i64), Result.Err(e) => Err(e), };",
        ),
        (
            "statements-then-return",
            "erg x = if c { erg y: i64 = 7; return Ok(y); } else { 3 }; return Ok(x as i64);",
        ),
        ("unannotated", "erg x = if c { return Ok(7); } else { 3 }; return Ok(x as i64);"),
        (
            "else-if-middle",
            "erg x = if d { 3 } else if c { return Ok(7); } else { 4 }; return Ok(x as i64);",
        ),
        (
            "else-if-first",
            "erg x = if c { return Ok(7); } else if d { 3 } else { 4 }; return Ok(x as i64);",
        ),
        (
            "nested",
            "erg x = if d { 3 } else { if c { return Ok(7); } else { 4 } }; return Ok(x as i64);",
        ),
        ("assigned", "erg x: Int = 0; x = if c { return Ok(7); } else { 3 }; return Ok(x as i64);"),
        ("operand", "erg x = 1 + if c { return Ok(7); } else { 2 }; return Ok(x as i64);"),
    ] {
        assert_clean_run(label, &program("i64", "Int", body), "107\n103\n");
    }
}

/// An arm of an `if` value or a `case` value that ends with `break` or `continue` leaves the
/// loop or goes to its next round and hands no value; the other arm's value reaches the owner.
///
/// REQ-CG-0009, REQ-CG-0011, BUG-0226
#[test]
fn a_conditional_value_arm_that_breaks_or_continues_hands_no_value() {
    for (label, body, expected) in [
        (
            "if-break",
            "erg n: Int = 0; loop { erg x = if c { break; } else { 3 }; n = x; break; } \
             return Ok(n as i64);",
            "100\n103\n",
        ),
        (
            "if-break-else",
            "erg n: Int = 0; loop { erg x = if d { 3 } else { break; }; n = x; break; } \
             return Ok(n as i64);",
            "100\n103\n",
        ),
        (
            "if-break-assigned",
            "erg x: Int = 0; loop { x = if c { break; } else { 3 }; break; } return Ok(x as i64);",
            "100\n103\n",
        ),
        (
            "if-continue",
            "erg n: Int = 0; repeat erg i in 0 .. 3 { \
             erg x = if i == 1 { continue; } else { i }; n += x; } return Ok(n as i64);",
            "102\n102\n",
        ),
        (
            "case-break",
            "erg n: Int = 0; loop { erg x = case c { true => { break; }, false => 3, }; n = x; \
             break; } return Ok(n as i64);",
            "100\n103\n",
        ),
        (
            "case-continue",
            "erg n: Int = 0; repeat erg i in 0 .. 3 { \
             erg x = case i { 1 => { continue; }, _ => i, }; n += x; } return Ok(n as i64);",
            "102\n102\n",
        ),
    ] {
        assert_clean_run(label, &program("i64", "Int", body), expected);
    }
}

/// An arm that leaves releases the owners it declared and those of the loop it leaves, an owned
/// payload of the other arm moves into the owner once, and a scalar that the arm wrote before it
/// leaves has the value it wrote.
///
/// REQ-CG-0009, REQ-CG-0010, BUG-0226
#[test]
fn an_if_value_arm_that_leaves_releases_its_owners_and_keeps_its_state() {
    for (label, body, expected) in [
        (
            "owned-return",
            "erg b = Buffer[2]; erg x = if c { erg t = Buffer[4]; \
             return Ok(buffer_length(buffer: abs t) as i64); } else { erg u = Buffer[1]; \
             buffer_length(buffer: abs u) }; return Ok((x + buffer_length(buffer: abs b)) as i64);",
            "104\n103\n",
        ),
        (
            "owned-break",
            "erg n: Int = 0; loop { erg t = Buffer[3]; erg x = if c { erg u = Buffer[4]; break; } \
             else { buffer_length(buffer: abs t) }; n = x; break; } return Ok(n as i64);",
            "100\n103\n",
        ),
        (
            "owned-payload",
            "erg r: Result[Buffer, Int] = if c { return Ok(9); } else { Ok(Buffer[5]) }; \
             return case r { Result.Ok(b) => Ok(buffer_length(buffer: abs b) as i64), \
             Result.Err(e) => Err(e), };",
            "109\n105\n",
        ),
        (
            "state-return",
            "erg n: Int = 0; erg x = if c { n = 5; return Ok(n as i64); } else { n = 4; 3 }; \
             return Ok((x + n) as i64);",
            "105\n107\n",
        ),
        (
            "state-break",
            "erg n: Int = 0; erg m: Int = 0; loop { erg x = if c { n = 5; break; } \
             else { n = 4; 3 }; m = x; break; } return Ok((m + n) as i64);",
            "105\n107\n",
        ),
    ] {
        assert_clean_run(label, &program("i64", "Int", body), expected);
    }
}
