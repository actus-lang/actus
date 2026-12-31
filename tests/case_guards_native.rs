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

/// GitHub issue #360: a number and a `Bool` are handed over by value, also beside a participant
/// that the call observes, and a guard that fails leaves both to the next pattern.
/// REQ-OWN-0011, REQ-OWN-0012
#[test]
fn a_guard_hands_a_number_or_a_bool_to_a_verb() {
    let source = "enum Holder { Full(Buffer, Int), Empty, }\n\
        struct Read { n: Int, }\n\
        verb same(erg n: Int) -> Int { return n; }\n\
        verb given(dat n: Int) -> Int { return n; }\n\
        verb negated(erg answer: Bool) -> Bool { return !answer; }\n\
        verb longer(abs b: Buffer, erg than: Int) -> Bool { return buffer_length(buffer: abs b) > than; }\n\
        verb passed[T](erg v: T) -> T { return v; }\n\
        verb pick(dat h: Holder, erg limit: Int) -> Int { case dat h {\n\
        Holder.Full(b, n) if longer(b: abs b, than: limit) => { drop(b); return 100 + n; },\n\
        Holder.Full(b, n) if same(n: n) > 5 => { drop(b); return 200 + n; },\n\
        Holder.Full(b, n) if given(n: dat n) == 4 && negated(answer: n > 4) => { drop(b); return 300 + n; },\n\
        Holder.Full(b, n) if passed(v: n) + passed[Int](v: 1) == 4 => { drop(b); return 400 + n; },\n\
        Holder.Full(b, n) if (Read { n: same(n: n), }).n == 2 => { drop(b); return 500 + n; },\n\
        Holder.Full(b, n) => { drop(b); return n; },\n\
        Holder.Empty => { return 0; }, }; }\n\
        verb main() -> Int {\n\
        println(int: pick(h: Holder.Full(Buffer[4], 6), limit: 3));\n\
        println(int: pick(h: Holder.Full(Buffer[2], 6), limit: 3));\n\
        println(int: pick(h: Holder.Full(Buffer[2], 4), limit: 3));\n\
        println(int: pick(h: Holder.Full(Buffer[2], 3), limit: 3));\n\
        println(int: pick(h: Holder.Full(Buffer[2], 2), limit: 3));\n\
        println(int: pick(h: Holder.Full(Buffer[2], 1), limit: 3));\n\
        println(int: pick(h: Holder.Empty, limit: 3));\n\
        return 0; }\n";
    assert_clean_run("value-arguments", source, "106\n206\n304\n403\n502\n1\n0\n");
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

/// REQ-PARSE-0001, REQ-OWN-0012, BUG-0240
#[test]
fn a_guarded_wildcard_over_an_enum_builds_in_value_and_statement_positions() {
    let source = "enum Mode { Idle, Busy, }\n\
        verb main() {\n\
        erg m = Mode.Busy;\n\
        erg busy = Mode.Busy;\n\
        erg r = case m { _ if m != busy => 1, _ => 2, };\n\
        println(int: r);\n\
        case m { _ if m == busy => { println(int: 3); }, _ => { println(int: 4); }, };\n\
        }\n";
    assert_clean_run("enum-wildcard", source, "2\n3\n");
}

/// REQ-PARSE-0001, REQ-OWN-0012, BUG-0240
#[test]
fn a_guarded_wildcard_returned_or_in_a_loop_statement_builds_and_runs() {
    let source = "enum Mode { Idle, Busy, }\n\
        verb kind(abs m: Mode, abs busy: Mode) -> Int {\n\
        return case m { _ if m == busy => 1, _ => 2, };\n\
        }\n\
        verb main() -> Int {\n\
        erg busy = Mode.Busy;\n\
        erg idle = Mode.Idle;\n\
        println(int: kind(m: abs busy, busy: abs busy));\n\
        println(int: kind(m: abs idle, busy: abs busy));\n\
        erg total = 0;\n\
        for erg i in 0..4 {\n\
        case i { _ if i > 1 => { total = total + 10; }, _ => { total = total + 1; }, };\n\
        }\n\
        println(int: total);\n\
        return 0;\n\
        }\n";
    assert_clean_run("loop-wildcard", source, "1\n2\n22\n");
}

/// REQ-PARSE-0001, REQ-OWN-0012, BUG-0240
#[test]
fn a_guarded_wildcard_over_an_integer_case_value_builds_and_runs() {
    let source = "verb main() {\n\
        erg n = 5;\n\
        erg r = case n { _ if n > 3 => 1, _ => 2, };\n\
        println(int: r);\n\
        }\n";
    assert_clean_run("int-wildcard", source, "1\n");
}

/// REQ-PARSE-0001, REQ-OWN-0012, BUG-0240
#[test]
fn a_guarded_wildcard_over_option_and_result_subjects_builds_and_runs() {
    let source = "verb half(abs n: Int) -> Option[Int] { if n > 0 { return Option[Int].Some(n); } return Option[Int].None; }\n\
        verb ok(abs n: Int) -> Result[Int, Int] { if n > 0 { return Ok(n); } return Err(n); }\n\
        verb main() -> Int {\n\
        erg big = 5;\n\
        erg o = half(n: abs big);\n\
        erg a = case o { _ if big > 9 => 1, Option.Some(x) => x, Option.None => 0, };\n\
        println(int: a);\n\
        erg zero = 0;\n\
        erg q = ok(n: abs zero);\n\
        erg b = case q { _ if big > 1 => 2, Result.Ok(x) => x, Result.Err(e) => e, };\n\
        println(int: b);\n\
        case o { _ if big > 1 => { println(int: 3); }, _ => { println(int: 4); }, };\n\
        return 0;\n\
        }\n";
    assert_clean_run("option-wildcard", source, "5\n2\n3\n");
}

/// REQ-PARSE-0001, REQ-OWN-0012, BUG-0240
#[test]
fn a_guarded_wildcard_over_an_owned_payload_releases_the_subject_once() {
    let source = "enum Holder { Full(Buffer), Empty, }\n\
        verb take(dat held: Buffer) -> Int { erg n = buffer_length(buffer: abs held); drop(held); return n; }\n\
        verb size(dat h: Holder, abs skip: Bool) -> Int {\n\
        return case dat h {\n\
        _ if skip => 7,\n\
        Holder.Full(b) => take(held: dat b),\n\
        Holder.Empty => 0,\n\
        };\n\
        }\n\
        verb peek(abs h: Holder, abs skip: Bool) -> Int {\n\
        erg r = case h {\n\
        _ if skip => 8,\n\
        Holder.Full(b) => buffer_length(buffer: abs b),\n\
        Holder.Empty => 0,\n\
        };\n\
        return r;\n\
        }\n\
        verb main() -> Int {\n\
        erg yes = true;\n\
        erg no = false;\n\
        println(int: size(h: Holder.Full(Buffer[3]), skip: abs yes));\n\
        println(int: size(h: Holder.Full(Buffer[4]), skip: abs no));\n\
        erg kept = Holder.Full(Buffer[5]);\n\
        println(int: peek(h: abs kept, skip: abs yes));\n\
        println(int: peek(h: abs kept, skip: abs no));\n\
        drop(kept);\n\
        return 0;\n\
        }\n";
    assert_clean_run("payload-wildcard", source, "7\n4\n8\n5\n");
}

/// Each owner that a guard makes and hands over is released once: by the verb that takes it, or by
/// the owner that takes it, whether the guard holds or not and also when a later guard is tried.
/// REQ-OWN-0011, REQ-CLEAN-0002
#[test]
fn an_owner_that_a_guard_makes_and_hands_over_is_released_once() {
    let source = "enum K { V(Int), }\n\
        struct Page { bytes: Buffer, id: Int, }\n\
        perform Drop for Page { verb drop(ins self: Page) { println(int: self.id); } }\n\
        struct Own { erg page: Page, n: Int, }\n\
        verb page(erg id: Int) -> Page { return Page { bytes: Buffer[4], id: id, }; }\n\
        verb wrap(dat page: Page, erg n: Int) -> Own { return Own { page: page, n: n, }; }\n\
        verb by_erg(erg page: Page, erg limit: Int) -> Bool { return page.id > limit; }\n\
        verb by_dat(dat page: Page, erg limit: Int) -> Bool { return page.id > limit; }\n\
        verb nested(dat own: Own) -> Bool { return own.n > 1; }\n\
        verb pick(erg n: Int) -> Int {\n\
        erg k = K.V(n);\n\
        return case k {\n\
        K.V(x) if by_erg(page: page(id: 10 + x), limit: 12) => 100,\n\
        K.V(x) if by_dat(page: Page { bytes: Buffer[2], id: 20 + x, }, limit: 21) => 200,\n\
        K.V(x) if nested(own: wrap(page: page(id: 30 + x), n: x)) || by_dat(page: page(id: 40 + x), limit: 40) => 300,\n\
        K.V(x) => 400,\n\
        };\n\
        }\n\
        verb main() -> Int {\n\
        for erg n in 0..4 { println(int: pick(n: n)); }\n\
        return 0;\n\
        }\n";
    let printed = "10\n20\n30\n40\n400\n11\n21\n31\n41\n300\n12\n22\n200\n13\n100\n";
    assert_clean_run("owners-made-in-guards", source, printed);
}
