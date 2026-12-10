//! Native execution of the explicit receiver call `verb(self: ROLE x, ...)`
//! in the positions where the method form `x.verb(...)` had a lowering path of
//! its own (ADR-0134, step B0): loops that carry an `ins` receiver, hoisted
//! `case` and `if` values, discarded results, nested arguments, constants,
//! `Result` payloads, `?`, generic bounds, field paths and exit status. Each
//! program is written only in the explicit form and must print and exit as the
//! method form did on every back end that is built in.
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

const BACKENDS_BUILT: usize =
    cfg!(feature = "llvm") as usize + cfg!(feature = "cranelift") as usize;

/// A number no other call in this test process has used, so tests that run in
/// parallel never share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Builds `source` on every back end that is built in, runs it, and checks
/// what it printed and the exit status.
fn assert_runs(label: &str, source: &str, expected_output: &str, expected_status: i32) {
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-explicit-parity-{label}-{backend}-{}", unique_suffix()));
        let input = root.with_extension("act");
        let binary = root.with_extension("bin");
        fs::write(&input, source).expect("write fixture");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
            .arg(&binary)
            .output()
            .expect("start the build");
        assert!(
            build.status.success(),
            "{label} on {backend}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let run = Command::new(&binary).output().expect("run the program");
        assert_eq!(String::from_utf8_lossy(&run.stdout), expected_output, "{label} on {backend}");
        assert_eq!(run.status.code(), Some(expected_status), "{label} on {backend}");
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(binary);
        ran += 1;
    }
    assert_eq!(ran, BACKENDS_BUILT, "{label}: every built back end runs");
}

const OPS: &str = "enum Fail { Bad, } struct C { n: Int, } struct W { erg inner: C, } \
role Ops { verb bump(ins self: Self) -> Int; verb get(abs self: Self) -> Int; \
verb eat(dat self: Self) -> Int; verb add(ins self: Self, erg k: Int) -> Int; \
verb tryget(abs self: Self) -> Result[Int, Fail]; } \
perform Ops for C { \
verb bump(ins self: C) -> Int { self.n = self.n + 1; return self.n; } \
verb get(abs self: C) -> Int { return self.n; } \
verb eat(dat self: C) -> Int { return self.n * 10; } \
verb add(ins self: C, erg k: Int) -> Int { self.n = self.n + k; return self.n; } \
verb tryget(abs self: C) -> Result[Int, Fail] { \
if self.n > 100 { return Result[Int, Fail].Err(Fail.Bad); } return Result[Int, Fail].Ok(self.n); } } \
verb plain_eat(dat self: C) -> Int { return self.n * 10; } \
const K: Int = 5; ";

/// Runs `body` as the text of `main` after `erg c = C { n: 1, };`; `main`
/// returns 0 after it.
fn assert_main(label: &str, body: &str, expected_output: &str) {
    let source = format!("{OPS}verb main() -> Int {{ erg c = C {{ n: 1, }}; {body} return 0; }}\n");
    assert_runs(label, &source, expected_output, 0);
}

/// REQ-TYPE-0012
#[test]
fn an_ins_receiver_in_a_loop_body_is_lent_on_every_iteration() {
    assert_main(
        "loop-body",
        "loop { erg x: Int = bump(self: ins c); println(int: x); if x > 3 { break; } }",
        "2\n3\n4\n",
    );
}

/// REQ-TYPE-0012
#[test]
fn an_ins_receiver_in_a_loop_condition_is_carried_across_iterations() {
    assert_main(
        "loop-condition",
        "loop { if bump(self: ins c) > 3 { break; } } println(int: c.n);",
        "4\n",
    );
}

/// REQ-TYPE-0012
#[test]
fn a_dat_receiver_is_moved_into_the_role_method_and_the_plain_verb() {
    assert_main("dat-performed", "erg x: Int = eat(self: dat c); println(int: x);", "10\n");
    assert_main("dat-plain", "erg x: Int = plain_eat(self: dat c); println(int: x);", "10\n");
}

/// REQ-TYPE-0012
#[test]
fn an_abs_view_receiver_is_read_by_the_role_method() {
    assert_main(
        "abs-view",
        "abs v = ref c; erg x: Int = get(self: abs v); println(int: x);",
        "1\n",
    );
}

/// REQ-TYPE-0012
#[test]
fn a_discarded_result_of_a_role_method_is_still_computed() {
    assert_main("discarded", "bump(self: ins c); println(int: c.n);", "2\n");
}

/// REQ-TYPE-0012
#[test]
fn arguments_after_the_receiver_are_evaluated_after_it() {
    assert_main(
        "argument-order",
        "erg x: Int = add(self: ins c, k: c.n + 1); println(int: x);",
        "3\n",
    );
    assert_main("constant", "erg x: Int = add(self: ins c, k: K); println(int: x);", "6\n");
    assert_main(
        "binary",
        "erg x: Int = bump(self: ins c) * 10 + bump(self: ins c); println(int: x);",
        "23\n",
    );
}

/// REQ-TYPE-0012, REQ-CG-0011
#[test]
fn a_role_method_inside_a_case_arm_or_an_if_value_runs_in_source_order() {
    assert_main(
        "case-arm",
        "erg k: Int = 1; erg x: Int = case k { 1 => bump(self: ins c) + bump(self: ins c), _ => 0, }; println(int: x);",
        "5\n",
    );
    assert_main(
        "if-value",
        "erg x: Int = if true { bump(self: ins c) } else { 0 }; println(int: x);",
        "2\n",
    );
}

/// REQ-TYPE-0012
#[test]
fn a_role_method_result_is_the_payload_of_a_result_constructor() {
    let source = format!(
        "{OPS}verb mk(ins c: C) -> Result[Int, Fail] {{ return Result[Int, Fail].Ok(bump(self: ins c)); }} \
         verb main() -> Int {{ erg c = C {{ n: 1, }}; erg r = mk(c: ins c); \
         case dat r {{ Result.Ok(v) => {{ println(int: v); }}, Result.Err(e) => {{ println(int: -1); }}, }}; return 0; }}\n"
    );
    assert_runs("result-payload", &source, "2\n", 0);
}

/// REQ-TYPE-0012
#[test]
fn a_try_on_a_role_method_result_returns_early_on_err_only() {
    for (label, value, expected) in [("ok", 5, "6\n"), ("err", 500, "-1\n")] {
        let source = format!(
            "{OPS}verb run(abs c: C) -> Result[Int, Fail] {{ erg v = tryget(self: abs c)?; \
             return Result[Int, Fail].Ok(v + 1); }} \
             verb main() -> Int {{ erg c = C {{ n: {value}, }}; erg r = run(c: ref c); \
             case dat r {{ Result.Ok(v) => {{ println(int: v); }}, Result.Err(e) => {{ println(int: -1); }}, }}; return 0; }}\n"
        );
        assert_runs(&format!("try-{label}"), &source, expected, 0);
    }
}

/// REQ-TYPE-0012
#[test]
fn a_generic_bound_receiver_in_a_loop_is_lent_to_the_role_method() {
    let source = format!(
        "{OPS}verb via[T: Ops](ins item: T) -> Int {{ loop {{ if bump(self: ins item) > 3 {{ break; }} }} return 7; }} \
         verb main() -> Int {{ erg c = C {{ n: 1, }}; println(int: via(item: ins c)); println(int: c.n); return 0; }}\n"
    );
    assert_runs("generic-loop", &source, "7\n4\n", 0);
}

/// REQ-TYPE-0012
#[test]
fn a_field_path_receiver_is_lent_or_moved_in_place() {
    let ins = format!(
        "{OPS}verb main() -> Int {{ erg w = W {{ inner: C {{ n: 1, }}, }}; \
         erg x: Int = bump(self: ins w.inner); println(int: x); println(int: w.inner.n); return 0; }}\n"
    );
    assert_runs("field-ins", &ins, "2\n2\n", 0);
    let dat = format!(
        "{OPS}verb main() -> Int {{ erg w = W {{ inner: C {{ n: 1, }}, }}; \
         erg x: Int = eat(self: dat w.inner); println(int: x); return 0; }}\n"
    );
    assert_runs("field-dat", &dat, "10\n", 0);
}

/// REQ-TYPE-0012
#[test]
fn the_result_of_a_role_method_is_the_exit_status() {
    let source = format!(
        "{OPS}verb main() -> Int {{ erg c = C {{ n: 1, }}; erg x: Int = bump(self: ins c); return x; }}\n"
    );
    assert_runs("exit-status", &source, "", 2);
}
