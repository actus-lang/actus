//! A `case` guard only reads (ADR-0016): a guard that fails returns what it
//! read and the next pattern receives the subject unconsumed. Each program runs
//! on every back end that is built in, under valgrind when it is installed, so
//! a payload that is released twice or not at all fails.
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
            .join(format!("actus-case-guard-{label}-{backend}-{}", unique_suffix()));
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
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{label} on {backend}");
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

/// REQ-OWN-0012
#[test]
fn a_failed_guard_leaves_the_payload_and_what_it_read_to_the_next_pattern() {
    let source = "enum Holder { Full(Buffer), Empty, }\n\
        verb big(abs b: Buffer) -> Bool { return buffer_length(buffer: abs b) > 2; }\n\
        verb consume(dat held: Buffer) { println(int: buffer_length(buffer: abs held)); drop(held); }\n\
        verb pick(dat h: Holder, dat extra: Buffer) { case dat h {\n\
        Holder.Full(b) if big(b: abs extra) => { println(int: 100); drop(b); drop(extra); },\n\
        Holder.Full(b) if big(b: abs b) => { println(int: 200); drop(b); drop(extra); },\n\
        Holder.Full(b) => { consume(held: dat b); drop(extra); },\n\
        Holder.Empty => { println(int: 0); drop(extra); }, }; }\n\
        verb main() -> Int {\n\
        erg one: Buffer = Buffer[1]; pick(h: Holder.Full(Buffer[1]), extra: dat one);\n\
        erg two: Buffer = Buffer[1]; pick(h: Holder.Full(Buffer[5]), extra: dat two);\n\
        erg three: Buffer = Buffer[3]; pick(h: Holder.Full(Buffer[1]), extra: dat three);\n\
        erg four: Buffer = Buffer[1]; pick(h: Holder.Empty, extra: dat four);\n\
        return 0; }\n";
    assert_clean_run("failed-guard", source, "1\n200\n100\n0\n");
}

/// REQ-VIEW-0008, REQ-OWN-0011, BUG-0166
#[test]
fn a_guard_compares_a_binding_with_a_variant_without_a_payload() {
    let source = "enum Mode { Idle, Busy, }\n\
        enum Shape { Circle(Int), Dot, }\n\
        verb area(abs s: Shape, abs m: Mode) -> Int { return case s {\n\
        Shape.Circle(r) if m == Mode.Idle => 1,\n\
        Shape.Circle(r) if m != Mode.Busy() => 2,\n\
        Shape.Circle(r) => 3,\n\
        Shape.Dot => 4, }; }\n\
        verb main() -> Int {\n\
        erg s = Shape.Circle(5); erg idle = Mode.Idle; erg busy = Mode.Busy;\n\
        println(int: area(s: abs s, m: abs idle));\n\
        println(int: area(s: abs s, m: abs busy));\n\
        return 0; }\n";
    assert_clean_run("variant-guard", source, "1\n3\n");
}

/// REQ-OWN-0012, REQ-CG-0009, REQ-CG-0011, BUG-0239
#[test]
fn a_failed_guard_of_a_case_value_that_a_binding_or_an_assignment_receives_is_skipped() {
    let source = "verb main() -> Int {\n\
        erg n = 5;\n\
        erg bound = case n { 5 if n > 9 => 2, _ => 3, };\n\
        println(int: bound);\n\
        erg assigned = 0;\n\
        assigned = case n { 5 if false => 2, _ => 4, };\n\
        println(int: assigned);\n\
        return 0; }\n";
    assert_clean_run("value-guard-owner", source, "3\n4\n");
}

/// REQ-OWN-0012, REQ-CG-0009, REQ-CG-0011, BUG-0239
#[test]
fn a_failed_guard_of_a_case_value_in_an_operand_an_argument_or_an_if_is_skipped() {
    let source = "verb main() -> Int {\n\
        erg n = 5;\n\
        erg sum = 10 + case n { 5 if false => 2, _ => 5, };\n\
        println(int: sum);\n\
        println(int: case n { 5 if false => 2, _ => 6, });\n\
        erg nested = if n > 1 { case n { 5 if false => 2, _ => 7, } } else { 0 };\n\
        println(int: nested);\n\
        return 0; }\n";
    assert_clean_run("value-guard-positions", source, "15\n6\n7\n");
}

/// REQ-OWN-0012, REQ-CG-0009, BUG-0239
#[test]
fn a_failed_guard_of_a_case_value_over_an_enum_is_skipped_and_a_true_one_is_taken() {
    let source = "enum Mode { Idle, Busy, }\n\
        verb main() -> Int {\n\
        erg m = Mode.Busy;\n\
        erg skipped = case m { Mode.Busy if false => 2, _ => 8, };\n\
        println(int: skipped);\n\
        erg taken = case m { Mode.Busy if true => 9, _ => 1, };\n\
        println(int: taken);\n\
        return 0; }\n";
    assert_clean_run("value-guard-enum", source, "8\n9\n");
}

/// REQ-OWN-0012, REQ-CG-0009, BUG-0239
#[test]
fn a_guard_of_a_case_value_reads_the_owned_payload_and_a_failed_one_releases_nothing() {
    let source = "enum Holder { Full(Buffer), Empty, }\n\
        verb big(abs b: Buffer) -> Bool { return buffer_length(buffer: abs b) > 2; }\n\
        verb take(dat held: Buffer) -> Int { erg n = buffer_length(buffer: abs held); drop(held); return n; }\n\
        verb size(dat h: Holder) -> Int {\n\
        erg r = case dat h {\n\
        Holder.Full(b) if big(b: abs b) => 100 + take(held: dat b),\n\
        Holder.Full(b) => take(held: dat b),\n\
        Holder.Empty => 0, };\n\
        return r; }\n\
        verb main() -> Int {\n\
        println(int: size(h: Holder.Full(Buffer[1])));\n\
        println(int: size(h: Holder.Full(Buffer[5])));\n\
        println(int: size(h: Holder.Empty));\n\
        return 0; }\n";
    assert_clean_run("value-guard-payload", source, "1\n105\n0\n");
}
