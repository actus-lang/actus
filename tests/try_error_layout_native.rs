//! A `?` returns the `Err` of its operand from the verb (ADR-0013, Error Propagation). The
//! operand's `Result` may hold another `Ok` type than the verb's own `Result`, and so have another
//! size and another offset of the `Err` payload: `Result[Buffer, Int]` puts the `Int` at byte 8,
//! `Result[Int, Int]` at byte 4. The `Err` path returned the operand in its own layout, so the
//! caller read the error from the wrong place (bug #220: LLVM read `Err(0)` instead of `Err(9)`,
//! Cranelift an uninitialised value). Each program reads the `Err` payload the caller receives,
//! on every back end that is built in, under valgrind when it is installed, so a wrong value, a
//! read of uninitialised memory, a leak and a double release of an owned error all fail.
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
            .join(format!("actus-try-error-{label}-{backend}-{}", unique_suffix()));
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

/// A verb that prints what a `Result[Int, Int]` holds: the error itself, or 100 plus the value.
const SHOW: &str = "verb show(dat r: Result[Int, Int]) { \
     println(int: case r { Result.Ok(n) => 100 + n, Result.Err(e) => e, }); } ";

/// `main` that calls `run(ok: false)` and then `run(ok: true)` and shows both results.
const MAIN_RUN: &str = "verb main() -> Int { { erg r = run(ok: false); show(r: dat r); } \
     { erg r = run(ok: true); show(r: dat r); } return 0; }\n";

/// A verb that fails with 9 or makes a two-byte buffer.
const LOAD: &str = "verb load(erg ok: Bool) -> Result[Buffer, Int] { \
     if ok { return Ok(Buffer[2]); } return Err(9); } ";

/// A verb that fails with 8 or yields a wide scalar 4. The value is bound with its type first, so
/// the `Ok` payload has its width before it is wrapped.
const COUNT: &str = "verb count(erg ok: Bool) -> Result[i64, Int] { erg wide: i64 = 4; \
     if ok { return Ok(wide); } return Err(8); } ";

/// BUG-0220
#[test]
fn a_try_on_a_buffer_result_hands_on_the_error_of_an_int_result() {
    let source = format!(
        "{SHOW}{LOAD}verb run(erg ok: Bool) -> Result[Int, Int] {{ erg owned = load(ok: ok)?; \
         return Ok(buffer_length(buffer: abs owned)); }} {MAIN_RUN}"
    );
    assert_clean_run("buffer-ok", &source, "9\n102\n");
}

/// BUG-0220
#[test]
fn a_try_on_a_wider_scalar_result_hands_on_the_error() {
    let source = format!(
        "{SHOW}{COUNT}verb run(erg ok: Bool) -> Result[Int, Int] {{ erg wide = count(ok: ok)?; \
         return Ok(wide as Int); }} {MAIN_RUN}"
    );
    assert_clean_run("scalar-ok", &source, "8\n104\n");
}

/// BUG-0220
#[test]
fn a_try_on_a_struct_or_enum_result_hands_on_the_error() {
    let source = format!(
        "{SHOW}struct Packet {{ bytes: Buffer, tag: Int, }} enum Holder {{ Full(Buffer), Empty, }} \
         verb packet(erg ok: Bool) -> Result[Packet, Int] {{ \
         if ok {{ return Ok(Packet {{ bytes: Buffer[3], tag: 4, }}); }} return Err(7); }} \
         verb holder(erg ok: Bool) -> Result[Holder, Int] {{ \
         if ok {{ return Ok(Holder.Full(Buffer[3])); }} return Err(6); }} \
         verb maybe(erg ok: Bool) -> Result[Option[Buffer], Int] {{ \
         if ok {{ return Ok(Option[Buffer].Some(Buffer[3])); }} return Err(5); }} \
         verb run(erg ok: Bool) -> Result[Int, Int] {{ erg p = packet(ok: ok)?; \
         erg h = holder(ok: ok)?; erg m = maybe(ok: ok)?; \
         erg total = buffer_length(buffer: abs p.bytes) + p.tag; \
         total = total + case dat h {{ Holder.Full(b) => buffer_length(buffer: abs b), \
         Holder.Empty => 0, }}; \
         total = total + case dat m {{ Option.Some(b) => buffer_length(buffer: abs b), \
         Option.None => 0, }}; return Ok(total); }} {MAIN_RUN}"
    );
    assert_clean_run("aggregate-ok", &source, "7\n113\n");
}

/// BUG-0220
#[test]
fn a_struct_or_enum_error_keeps_every_field_through_a_try() {
    let source = "struct Fail { code: Int, line: Int, } enum Kind { Code(Int), Unknown, } \
         verb load(erg ok: Bool) -> Result[Buffer, Fail] { if ok { return Ok(Buffer[2]); } \
         return Err(Fail { code: 9, line: 7, }); } \
         verb kind(erg ok: Bool) -> Result[Buffer, Kind] { if ok { return Ok(Buffer[2]); } \
         return Err(Kind.Code(6)); } \
         verb run(erg ok: Bool) -> Result[Int, Fail] { erg owned = load(ok: ok)?; \
         return Ok(buffer_length(buffer: abs owned)); } \
         verb sort(erg ok: Bool) -> Result[Int, Kind] { erg owned = kind(ok: ok)?; \
         return Ok(buffer_length(buffer: abs owned)); } \
         verb main() -> Int { erg r = run(ok: false); \
         println(int: case dat r { Result.Ok(n) => 100 + n, \
         Result.Err(f) => f.code * 10 + f.line, }); \
         erg s = sort(ok: false); println(int: case dat s { Result.Ok(n) => 100 + n, \
         Result.Err(k) => case k { Kind.Code(c) => c, Kind.Unknown => 50, }, }); \
         erg t = sort(ok: true); println(int: case dat t { Result.Ok(n) => 100 + n, \
         Result.Err(k) => case k { Kind.Code(c) => c, Kind.Unknown => 50, }, }); \
         return 0; }\n";
    assert_clean_run("aggregate-err", source, "97\n6\n102\n");
}

/// The owned error is moved into the caller's `Result` once: it is neither leaked nor released
/// twice.
/// BUG-0220
#[test]
fn a_buffer_error_is_moved_once_through_a_try() {
    let source = "struct Packet { bytes: Buffer, tag: Int, } \
         verb load(erg ok: Bool) -> Result[Packet, Buffer] { \
         if ok { return Ok(Packet { bytes: Buffer[3], tag: 4, }); } return Err(Buffer[9]); } \
         verb run(erg ok: Bool) -> Result[Int, Buffer] { erg packet = load(ok: ok)?; \
         return Ok(buffer_length(buffer: abs packet.bytes) + packet.tag); } \
         verb main() -> Int { erg r = run(ok: false); println(int: case dat r { \
         Result.Ok(n) => 100 + n, Result.Err(b) => buffer_length(buffer: abs b), }); \
         erg s = run(ok: true); println(int: case dat s { \
         Result.Ok(n) => 100 + n, Result.Err(b) => buffer_length(buffer: abs b), }); \
         return 0; }\n";
    assert_clean_run("buffer-err", source, "9\n107\n");
}

/// A `?` statement, a `?` assignment, and a `?` inside a loop and inside nested blocks.
/// BUG-0220
#[test]
fn every_try_statement_form_hands_on_the_error() {
    let source = format!(
        "{SHOW}{LOAD}{COUNT}verb statement(erg ok: Bool) -> Result[Int, Int] {{ \
         count(ok: ok)?; return Ok(1); }} \
         verb assign(erg ok: Bool) -> Result[Int, Int] {{ erg owned = Buffer[5]; \
         owned = load(ok: ok)?; return Ok(buffer_length(buffer: abs owned)); }} \
         verb looped(erg ok: Bool) -> Result[Int, Int] {{ erg total = 0; \
         for erg index in 0..3 {{ erg b = load(ok: ok || index < 2)?; \
         total = total + buffer_length(buffer: abs b); }} return Ok(total); }} \
         verb nested(erg ok: Bool) -> Result[Int, Int] {{ erg keep = Buffer[1]; \
         {{ erg inner = Buffer[3]; {{ erg b = load(ok: ok)?; drop(b); }} drop(inner); }} \
         return Ok(buffer_length(buffer: abs keep)); }} \
         verb main() -> Int {{ \
         {{ erg r = statement(ok: false); show(r: dat r); }} \
         {{ erg r = statement(ok: true); show(r: dat r); }} \
         {{ erg r = assign(ok: false); show(r: dat r); }} \
         {{ erg r = assign(ok: true); show(r: dat r); }} \
         {{ erg r = looped(ok: false); show(r: dat r); }} \
         {{ erg r = looped(ok: true); show(r: dat r); }} \
         {{ erg r = nested(ok: false); show(r: dat r); }} \
         {{ erg r = nested(ok: true); show(r: dat r); }} return 0; }}\n"
    );
    assert_clean_run("statements", &source, "8\n101\n9\n102\n9\n106\n9\n101\n");
}

/// A `?` in the arm of an `if` and of a `case` whose value an owner receives, in the condition of
/// an `if` and of an `else if`, and nested in an arithmetic expression.
/// REQ-CLEAN-0042, REQ-CLEAN-0047, REQ-CLEAN-0048, REQ-CLEAN-0049, REQ-CLEAN-0050, BUG-0220
#[test]
fn a_try_in_a_value_arm_a_condition_or_an_operand_hands_on_the_error() {
    let source = format!(
        "{SHOW}{LOAD}{COUNT}verb arm(erg ok: Bool) -> Result[Int, Int] {{ erg pick = true; \
         erg n = if pick {{ erg b = load(ok: ok)?; buffer_length(buffer: abs b) }} else {{ 0 }}; \
         return Ok(n); }} \
         verb case_arm(erg ok: Bool) -> Result[Int, Int] {{ erg mode = 0; erg zero: i64 = 0; \
         erg n: i64 = case mode {{ 0 => count(ok: ok)?, _ => zero, }}; return Ok(n as Int); }} \
         verb condition(erg ok: Bool) -> Result[Int, Int] {{ \
         if count(ok: ok)? > 3 {{ return Ok(1); }} return Ok(2); }} \
         verb chain(erg ok: Bool) -> Result[Int, Int] {{ erg first = false; \
         erg n = if first {{ 5 }} else if count(ok: ok)? > 3 {{ 6 }} else {{ 7 }}; \
         return Ok(n); }} \
         verb operand(erg ok: Bool) -> Result[Int, Int] {{ \
         erg total = count(ok: true)? + count(ok: ok)?; return Ok(total as Int); }} \
         verb main() -> Int {{ \
         {{ erg r = arm(ok: false); show(r: dat r); }} {{ erg r = arm(ok: true); show(r: dat r); }} \
         {{ erg r = case_arm(ok: false); show(r: dat r); }} \
         {{ erg r = case_arm(ok: true); show(r: dat r); }} \
         {{ erg r = condition(ok: false); show(r: dat r); }} \
         {{ erg r = condition(ok: true); show(r: dat r); }} \
         {{ erg r = chain(ok: false); show(r: dat r); }} \
         {{ erg r = chain(ok: true); show(r: dat r); }} \
         {{ erg r = operand(ok: false); show(r: dat r); }} \
         {{ erg r = operand(ok: true); show(r: dat r); }} return 0; }}\n"
    );
    assert_clean_run("values", &source, "9\n102\n8\n104\n8\n101\n8\n106\n8\n108\n");
}

/// A `?` in a generic verb and in a role method.
/// BUG-0220
#[test]
fn a_try_in_a_generic_verb_or_a_role_method_hands_on_the_error() {
    let source = format!(
        "{SHOW}{LOAD}struct Factory {{ ok: Bool, }} \
         role Measure {{ verb measure(abs self: Self) -> Result[Int, Int]; }} \
         perform Measure for Factory {{ verb measure(abs self: Factory) -> Result[Int, Int] {{ \
         erg owned = load(ok: self.ok)?; return Ok(buffer_length(buffer: abs owned)); }} }} \
         verb wrap[T](erg ok: Bool, abs seed: T) -> Result[Int, Int] {{ \
         erg owned = load(ok: ok)?; return Ok(buffer_length(buffer: abs owned)); }} \
         verb main() -> Int {{ erg seed = Buffer[1]; \
         {{ erg r = wrap(ok: false, seed: abs seed); show(r: dat r); }} \
         {{ erg r = wrap(ok: true, seed: abs seed); show(r: dat r); }} \
         {{ erg f = Factory {{ ok: false, }}; erg r = measure(self: abs f); show(r: dat r); }} \
         {{ erg f = Factory {{ ok: true, }}; erg r = measure(self: abs f); show(r: dat r); }} \
         return 0; }}\n"
    );
    assert_clean_run("generic-role", &source, "9\n102\n9\n102\n");
}
