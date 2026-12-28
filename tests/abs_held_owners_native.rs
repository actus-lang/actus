//! A fresh owner that an `abs` binding holds (ADR-0146 [B8], bug #202) is released once where
//! the binding's scope ends, on every exit of it: `abs view = ref Buffer[1];` leaked it before.
//! An `if` or `case` whose every branch makes a fresh owner is that owner on every path. A
//! program that holds a fresh owner on one path and a view on another writes the difference (bug
//! #207): one `abs` binding in each branch, or an `erg` binding that owns the fresh buffer and an
//! `abs` binding that views it or the other buffer. Each program runs on every back end that is built in, under valgrind when it is
//! installed, so a leak, a double free and a read of freed memory all fail.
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
/// with 99 on a definite leak or an invalid access, and checks that it prints `expected` and
/// exits with 0. Without valgrind the test reports that it did not run.
fn assert_clean_run(label: &str, source: &str, expected: &str) {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-abs-held-{label}-{backend}-{}", unique_suffix()));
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
            .args(["--error-exitcode=99", "--leak-check=full", "--errors-for-leak-kinds=definite"])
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

/// A verb that returns a view of its parameter, and one that makes a fresh buffer.
const VERBS: &str = "verb sub(abs input: Buffer) -> abs Buffer { return input; } \
                     verb make() -> Buffer { return Buffer[4]; } ";

/// REQ-CLEAN-0082, BUG-0202
#[test]
fn a_fresh_buffer_held_by_an_abs_binding_is_released_once() {
    let source = "verb main() -> Int { abs view = ref Buffer[1]; \
                  println(int: buffer_length(buffer: abs view)); return 0; }\n";
    assert_clean_run("literal", source, "1\n");
}

/// REQ-CLEAN-0082, BUG-0202
#[test]
fn the_owned_result_of_a_call_held_by_an_abs_binding_is_released_once() {
    let source = format!(
        "{VERBS}verb main() -> Int {{ {{ abs view = ref make(); \
         println(int: buffer_length(buffer: abs view)); }} return 0; }}\n"
    );
    assert_clean_run("call", &source, "4\n");
}

/// REQ-CLEAN-0082, BUG-0202
#[test]
fn an_if_whose_branches_all_make_a_buffer_releases_the_one_that_ran() {
    let source = "verb pick(erg flag: Bool) { \
                  abs view = ref if flag { Buffer[2] } else { Buffer[1] }; \
                  println(int: buffer_length(buffer: abs view)); } \
                  verb main() -> Int { pick(flag: true); pick(flag: false); return 0; }\n";
    assert_clean_run("all-fresh", source, "2\n1\n");
}

/// REQ-CLEAN-0082, REQ-VIEW-0094, BUG-0202, BUG-0207
#[test]
fn a_held_value_in_each_branch_is_released_when_its_branch_ran() {
    let source = format!(
        "{VERBS}verb pick(erg flag: Bool) {{ erg buffer = Buffer[3]; buffer[0] = 9; \
         if flag {{ abs view = ref sub(input: abs buffer); \
         println(int: buffer_length(buffer: abs view)); }} \
         else {{ abs view = ref Buffer[1]; println(int: buffer_length(buffer: abs view)); }} \
         println(int: buffer[0]); drop(buffer); }} \
         verb main() -> Int {{ pick(flag: true); pick(flag: false); return 0; }}\n"
    );
    assert_clean_run("mixed-if", &source, "3\n9\n1\n9\n");
}

/// REQ-CLEAN-0082, REQ-VIEW-0094, BUG-0202, BUG-0207
#[test]
fn a_held_value_in_each_case_arm_is_released_when_its_arm_ran() {
    let source = format!(
        "{VERBS}verb pick(erg mode: Int) {{ erg buffer = Buffer[3]; case mode {{ \
         0 => {{ abs view = ref Buffer[5]; println(int: buffer_length(buffer: abs view)); }}, \
         1 => {{ abs view = ref sub(input: abs buffer); \
         println(int: buffer_length(buffer: abs view)); }}, \
         _ => {{ abs view = ref make(); println(int: buffer_length(buffer: abs view)); }}, }}; }} \
         verb main() -> Int {{ pick(mode: 0); pick(mode: 1); pick(mode: 2); return 0; }}\n"
    );
    assert_clean_run("mixed-case", &source, "5\n3\n4\n");
}

/// REQ-CLEAN-0082, REQ-CLEAN-0022, BUG-0202, BUG-0207
#[test]
fn a_held_buffer_is_released_on_continue_break_and_return_in_a_loop() {
    let source = format!(
        "{VERBS}verb run(erg stop: Int) -> Int {{ erg buffer = Buffer[3]; erg index = 0; \
         loop {{ index = index + 1; erg fresh = Buffer[1]; \
         abs view = ref if index % 2 == 0 {{ sub(input: abs buffer) }} \
         else {{ sub(input: abs fresh) }}; \
         if index == stop {{ return buffer_length(buffer: abs view); }} \
         if index == 5 {{ break; }} \
         if index == 2 {{ continue; }} \
         println(int: buffer_length(buffer: abs view)); }} return 0; }} \
         verb main() -> Int {{ println(int: run(stop: 4)); println(int: run(stop: 3)); \
         println(int: run(stop: 9)); return 0; }}\n"
    );
    assert_clean_run("loop-exits", &source, "1\n1\n3\n1\n1\n1\n1\n3\n0\n");
}

/// A fresh owner that an `abs` field or payload would observe is bound to an `erg` binding
/// first; the binding's scope releases it once and the holder only observes.
/// REQ-VIEW-0098, BUG-0215
#[test]
fn a_fresh_buffer_bound_first_and_observed_by_an_abs_field_is_released_once() {
    let source = format!(
        "{VERBS}struct Held {{ abs b: Buffer, }} enum Slot {{ Kept(abs Buffer), Empty, }} \
         struct Factory {{ size: Int, }} role Maker {{ verb produce(abs self: Self) -> Buffer; }} \
         perform Maker for Factory {{ verb produce(abs self: Factory) -> Buffer {{ return Buffer[2]; }} }} \
         verb main() -> Int {{ erg buffer = make(); erg held = Held {{ b: buffer, }}; \
         println(int: buffer_length(buffer: abs held.b)); \
         erg literal = Buffer[1]; erg slot = Slot.Kept(literal); \
         case slot {{ Slot.Kept(view) => println(int: buffer_length(buffer: abs view)), \
         Slot.Empty => println(int: 0), }}; \
         erg factory = Factory {{ size: 2, }}; erg made = produce(self: abs factory); \
         erg other = Held {{ b: made, }}; println(int: buffer_length(buffer: abs other.b)); \
         return 0; }}\n"
    );
    assert_clean_run("bound-first-field", &source, "4\n1\n2\n");
}

/// A role whose method makes a fresh buffer, a factory that performs it, and verbs that make a
/// buffer, may fail, or only check.
const MAKERS: &str = "struct Factory { size: Int, } role Maker { verb produce(abs self: Self) -> Buffer; } \
     perform Maker for Factory { verb produce(abs self: Factory) -> Buffer { return Buffer[2]; } } \
     verb make_result() -> Result[Buffer, Int] { return Ok(Buffer[5]); } \
     verb check() -> Result[Int, Int] { return Ok(1); } ";

/// The owned result of a role method, held by an `abs` binding alone, through a generic
/// receiver, or as one branch of an `if` whose branches all make fresh owners, is released once.
/// REQ-CLEAN-0082, BUG-0216
#[test]
fn the_owned_result_of_a_role_method_held_by_an_abs_binding_is_released_once() {
    let source = format!(
        "{VERBS}{MAKERS}verb hold[T: Maker](abs maker: T) -> Int {{ \
         abs view = ref produce(self: abs maker); return buffer_length(buffer: abs view); }} \
         verb pick(erg flag: Bool) {{ erg factory = Factory {{ size: 1, }}; \
         abs view = ref if flag {{ produce(self: abs factory) }} else {{ make() }}; \
         println(int: buffer_length(buffer: abs view)); }} \
         verb main() -> Int {{ erg factory = Factory {{ size: 1, }}; \
         {{ abs view = ref produce(self: abs factory); \
         println(int: buffer_length(buffer: abs view)); }} \
         println(int: hold(maker: abs factory)); pick(flag: true); pick(flag: false); \
         return 0; }}\n"
    );
    assert_clean_run("role-method", &source, "2\n2\n2\n4\n");
}

/// A branch that ends with an owner it declares makes a fresh owner, so an `if` whose branches
/// all do is released once by the binding's scope.
/// REQ-CLEAN-0082, BUG-0216
#[test]
fn an_owner_made_in_every_branch_and_held_by_an_abs_binding_is_released_once() {
    let source = format!(
        "{VERBS}verb pick(erg flag: Bool) {{ \
         abs view = ref if flag {{ erg made = make(); made }} else {{ Buffer[1] }}; \
         println(int: buffer_length(buffer: abs view)); }} \
         verb main() -> Int {{ pick(flag: true); pick(flag: false); return 0; }}\n"
    );
    assert_clean_run("branch-owner", &source, "4\n1\n");
}

/// The programs that `E1061` asks for instead of a fresh owner beside a view: an `erg` binding
/// owns the fresh buffer, made by a call or by a `?`, and the `abs` binding views it or the other
/// buffer. A `?` in an arm whose branches all yield views leaves nothing to release.
/// REQ-CLEAN-0082, REQ-VIEW-0094, BUG-0216
#[test]
fn a_fresh_buffer_bound_first_and_viewed_by_an_abs_binding_is_released_once() {
    let source = format!(
        "{VERBS}{MAKERS}verb pick(erg flag: Bool) -> Result[Int, Int] {{ erg buffer = Buffer[3]; \
         erg made = make(); abs view = ref if flag {{ ref made }} else {{ ref buffer }}; \
         println(int: buffer_length(buffer: abs view)); \
         erg tried = make_result()?; abs seen = ref if flag {{ ref tried }} else {{ ref buffer }}; \
         println(int: buffer_length(buffer: abs seen)); \
         abs part = ref if flag {{ check()?; sub(input: abs made) }} else {{ sub(input: abs buffer) }}; \
         return Ok(buffer_length(buffer: abs part)); }} \
         verb main() -> Int {{ erg first = pick(flag: true); erg second = pick(flag: false); \
         println(int: case first {{ Result.Ok(n) => n, Result.Err(e) => e, }}); \
         println(int: case second {{ Result.Ok(n) => n, Result.Err(e) => e, }}); return 0; }}\n"
    );
    assert_clean_run("bound-first-view", &source, "4\n5\n3\n3\n4\n3\n");
}

/// An `abs` field whose value is an `if` with a `?` in an arm and `ref` branches observes one of
/// two owners and releases nothing; it double freed before. The `?` returns early with both owners
/// released once.
/// REQ-VIEW-0094, REQ-CLEAN-0047, REQ-CLEAN-0048, BUG-0217
#[test]
fn an_abs_field_of_ref_branches_with_a_try_in_an_arm_releases_nothing() {
    let source = "struct Held { abs b: Buffer, } \
         verb check(erg ok: Bool) -> Result[Int, Int] { if ok { return Ok(1); } return Err(9); } \
         verb run(erg flag: Bool, erg ok: Bool) -> Result[Int, Int] { \
         erg a = Buffer[3]; erg b = Buffer[5]; \
         erg held = Held { b: if flag { check(ok: ok)?; ref a } else { ref b }, }; \
         return Ok(buffer_length(buffer: abs held.b)); } \
         verb show(erg result: Result[Int, Int]) { \
         println(int: case result { Result.Ok(n) => n, Result.Err(e) => e, }); } \
         verb main() -> Int { show(result: run(flag: true, ok: true)); \
         show(result: run(flag: false, ok: true)); show(result: run(flag: true, ok: false)); \
         return 0; }\n";
    assert_clean_run("ref-branch-field", source, "3\n5\n9\n");
}

/// The payload of a `?` that is the value of an arm is the buffer the binding receives on that
/// path, so the binding releases it once like the buffer of any other arm, held by an `erg` or by
/// an `abs` binding; it leaked on every path before. An `Err` returns early with nothing to
/// release.
/// REQ-CLEAN-0050, REQ-CLEAN-0082, BUG-0218
#[test]
fn a_buffer_that_a_try_arm_yields_is_released_once() {
    let source = "verb make() -> Buffer { return Buffer[3]; } \
         verb load(erg ok: Bool) -> Result[Buffer, Int] { if ok { return Ok(Buffer[2]); } \
         return Err(9); } \
         verb run(erg flag: Bool, erg ok: Bool) -> Result[Int, Int] { \
         erg owned = if flag { load(ok: ok)? } else { make() }; \
         abs view = ref case flag { true => load(ok: ok)?, false => make(), }; \
         return Ok(buffer_length(buffer: abs owned) * 10 + buffer_length(buffer: abs view)); } \
         verb show(erg result: Result[Int, Int]) { \
         println(int: case result { Result.Ok(n) => n, Result.Err(_) => 0 - 1, }); } \
         verb main() -> Int { show(result: run(flag: true, ok: true)); \
         show(result: run(flag: false, ok: true)); show(result: run(flag: true, ok: false)); \
         return 0; }\n";
    assert_clean_run("try-arm", source, "22\n33\n-1\n");
}

/// A part of an owner that every arm declares is a fresh owner that the binding holds, so it is
/// released once where the scope of the binding ends, and the arm releases the rest of the owner;
/// the part was never released before.
/// REQ-CLEAN-0097, REQ-CLEAN-0082
#[test]
fn a_part_of_an_owner_that_an_arm_declares_is_released_once() {
    let source = "struct Sheet { erg page: Buffer, erg note: Buffer, } \
         verb sheet(erg n: Int) -> Sheet { return Sheet { page: Buffer[n], note: Buffer[1], }; } \
         verb run(erg flag: Bool) -> Int { \
         abs view = ref if flag { erg made = sheet(n: 3); made.page } else { \
         erg other = sheet(n: 4); other.page }; \
         abs read = ref (if flag { erg made = sheet(n: 5); made } else { \
         erg made = sheet(n: 6); made }).page; \
         return buffer_length(buffer: abs view) * 10 + buffer_length(buffer: abs read); } \
         verb main() -> Int { println(int: run(flag: true)); println(int: run(flag: false)); \
         return 0; }\n";
    assert_clean_run("part-of-an-arm-owner", source, "35\n46\n");
}

/// GitHub issue #317: a placed value that only an `abs` binding or an `abs` argument observes was
/// never released.
/// REQ-CLEAN-0082, REQ-VIEW-0098
#[test]
fn a_placed_value_held_by_an_abs_binding_is_released_once() {
    let types = "struct Node { erg bytes: Buffer, erg id: Int, } \
        perform Drop for Node { verb drop(ins self: Node) { println(int: 0 - self.id); } } \
        verb see(abs n: Node) -> Int { return n.id; } ";
    let node = |id: &str| format!("Node {{ bytes: Buffer[3], id: {id}, }}");
    for (label, body, expected) in [
        (
            "placed",
            format!("abs v = ref place(arena: ins one, value: {}); println(int: v.id);", node("1")),
            "1\n-1\n",
        ),
        (
            "placed-in-turns",
            format!(
                "for erg k: Int in 1..3 {{ abs v = ref place(arena: ins one, value: {}); \
                 println(int: v.id); }} println(int: 9);",
                node("k")
            ),
            "1\n-1\n2\n-2\n9\n",
        ),
        (
            "placed-argument",
            format!("println(int: see(n: abs place(arena: ins one, value: {})));", node("4")),
            "-4\n4\n",
        ),
        (
            "placed-in-arms",
            format!(
                "erg k = 1; abs v = ref case k {{ 1 => place(arena: ins one, value: {}), _ => {}, }}; \
                 println(int: v.id);",
                node("5"),
                node("6")
            ),
            "5\n-5\n",
        ),
    ] {
        let source =
            format!("{types}verb main() -> Int {{ erg one = Arena[256](); {body} return 0; }}\n");
        assert_clean_run(label, &source, expected);
    }
}
