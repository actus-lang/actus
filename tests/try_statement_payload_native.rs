//! A `?` statement (`load()?;`) yields, on the `Ok` path, a payload that no binding receives: a
//! fresh owner that no participant takes, like the result of `make();`. It is a temporary of the
//! statement and is released at the end of it (ADR-0125, REQ-CLEAN-0083). The lowering jumped on
//! without releasing it, so an owned payload leaked on both back ends and the drop contract of a
//! payload never ran (bug #221). Each program prints the drop output of the payloads and the
//! value the caller receives, on every back end that is built in, under valgrind when it is
//! installed, so a leak, a double release and a release in the wrong place all fail.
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
            .join(format!("actus-try-payload-{label}-{backend}-{}", unique_suffix()));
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

/// A payload with a drop contract that prints its id, so the output shows where it is released.
const TRACKER: &str = "struct Tracker { id: Int, } \
     perform Drop for Tracker { verb drop(ins self: Tracker) { println(int: self.id); } } \
     verb tracked(erg ok: Bool, erg id: Int) -> Result[Tracker, Int] { \
     if ok { return Ok(Tracker { id: id, }); } return Err(8); } ";

/// A verb that fails with 9 or makes a two-byte buffer.
const LOAD: &str = "verb load(erg ok: Bool) -> Result[Buffer, Int] { \
     if ok { return Ok(Buffer[2]); } return Err(9); } ";

/// `main` that calls `run(ok: true)` and then `run(ok: false)` and prints what each returns: the
/// error itself, or 100 plus the value.
const MAIN_RUN: &str = "verb main() -> Int { \
     erg r = run(ok: true); println(int: case dat r { Result.Ok(n) => 100 + n, Result.Err(e) => e, }); \
     erg s = run(ok: false); println(int: case dat s { Result.Ok(n) => 100 + n, Result.Err(e) => e, }); \
     return 0; }\n";

/// The payload is released at the end of its own statement, before the next one runs, and the
/// `Err` path releases nothing it does not hold.
/// REQ-CLEAN-0083, REQ-CLEAN-0040, BUG-0221
#[test]
fn the_payload_of_a_try_statement_is_released_at_the_end_of_the_statement() {
    let source = format!(
        "{TRACKER}{LOAD}verb run(erg ok: Bool) -> Result[Int, Int] {{ \
         tracked(ok: true, id: 11)?; println(int: 12); load(ok: ok)?; \
         tracked(ok: ok, id: 13)?; return Ok(1); }} {MAIN_RUN}"
    );
    assert_clean_run("statement", &source, "11\n12\n13\n101\n11\n12\n9\n");
}

/// A `?` statement in a loop releases the payload of every iteration, and one in a nested block
/// releases it before the block's own owners.
/// REQ-CLEAN-0083, BUG-0221
#[test]
fn the_payload_of_a_try_statement_in_a_loop_or_a_nested_block_is_released() {
    let source = format!(
        "{TRACKER}{LOAD}verb run(erg ok: Bool) -> Result[Int, Int] {{ erg total = 0; \
         for erg index in 0..3 {{ load(ok: ok || index < 2)?; \
         tracked(ok: true, id: 20 + index)?; total = total + 1; }} \
         {{ erg inner = Buffer[3]; {{ load(ok: ok)?; tracked(ok: true, id: 30)?; }} \
         total = total + buffer_length(buffer: abs inner); }} return Ok(total); }} {MAIN_RUN}"
    );
    assert_clean_run("loop-block", &source, "20\n21\n22\n30\n106\n20\n21\n9\n");
}

/// A `?` statement among the statements of an arm whose value an owner receives releases its
/// payload in the arm, and the arm still yields its value.
/// REQ-CLEAN-0083, REQ-CLEAN-0050, BUG-0221
#[test]
fn the_payload_of_a_try_statement_in_a_value_arm_is_released() {
    let source = format!(
        "{TRACKER}{LOAD}verb run(erg ok: Bool) -> Result[Int, Int] {{ \
         erg n = if ok {{ tracked(ok: true, id: 41)?; load(ok: ok)?; 5 }} \
         else {{ tracked(ok: true, id: 42)?; load(ok: ok)?; 6 }}; return Ok(n); }} {MAIN_RUN}"
    );
    assert_clean_run("value-arm", &source, "41\n105\n42\n9\n");
}

/// A `?` that is an arm of a `case` statement, written with or without a block, hands its payload to
/// no participant, so the payload is released in the arm.
/// REQ-CLEAN-0083, REQ-CLEAN-0040
#[test]
fn the_payload_of_a_try_that_is_an_arm_of_a_case_statement_is_released() {
    let source = format!(
        "{TRACKER}{LOAD}verb run(erg ok: Bool) -> Result[Int, Int] {{ \
         case ok {{ true => tracked(ok: true, id: 51)?, false => Tracker {{ id: 52, }}, }}; \
         case ok {{ true => load(ok: true)?, false => {{ load(ok: true)?; }}, }}; \
         if ok {{ case ok {{ true => tracked(ok: true, id: 53)?, _ => tracked(ok: ok, id: 54)?, }}; }} \
         println(int: 55); load(ok: ok)?; return Ok(3); }} {MAIN_RUN}"
    );
    assert_clean_run("case-arm", &source, "51\n53\n55\n103\n52\n55\n9\n");
}

/// A payload that is a struct holding a buffer, or an enum whose variant holds one, is released
/// with every part it owns.
/// REQ-CLEAN-0083, BUG-0221
#[test]
fn a_struct_or_enum_payload_of_a_try_statement_is_released() {
    let source = format!(
        "struct Packet {{ bytes: Buffer, tag: Int, }} enum Holder {{ Full(Buffer), Empty, }} \
         verb packet(erg ok: Bool) -> Result[Packet, Int] {{ \
         if ok {{ return Ok(Packet {{ bytes: Buffer[3], tag: 4, }}); }} return Err(7); }} \
         verb holder(erg ok: Bool) -> Result[Holder, Int] {{ \
         if ok {{ return Ok(Holder.Full(Buffer[3])); }} return Err(6); }} \
         verb run(erg ok: Bool) -> Result[Int, Int] {{ holder(ok: true)?; packet(ok: ok)?; \
         return Ok(2); }} {MAIN_RUN}"
    );
    assert_clean_run("aggregate", &source, "102\n7\n");
}
