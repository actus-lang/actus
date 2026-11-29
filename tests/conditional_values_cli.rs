//! Conditional values (ADR-0133, bugs #145 and #146). These tests drive the
//! CLI. The forms that code generation lowers with branches run on every back
//! end that is built in: the branch that is not taken takes no part (nothing it
//! reads, divides, indexes or prints happens) and the statements of the taken
//! branch run once, with their writes visible afterwards. The forms that it
//! does not lower yet are rejected by `check` with `E1150`, the text that says
//! how to bind the value first, and the hint that names `actus explain`.
#![cfg(unix)]

use std::fs;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A number no other call in this test process has used, so tests that run in
/// parallel never share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
#[cfg(feature = "cranelift")]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(feature = "cranelift"))]
const CRANELIFT: Option<&str> = None;

const PRELUDE: &str = "struct P { x: Int, } \
verb side(erg n: Int) -> Int { print(int: n); return n; } \
verb show(erg n: Int) { print(int: n); } ";

/// An argument that is an `if` with calls: rejected until stage 2.
const IF_CALLS_ARGUMENT: &str = "verb main() -> Int { erg c: Int = 0; \
show(n: if c == 0 { side(n: 1) } else { side(n: 2) }); return 0; }";

fn write_source(label: &str, source: &str) -> std::path::PathBuf {
    let input = std::env::temp_dir()
        .join(format!("actus-conditional-value-{label}-{}", unique_suffix()))
        .with_extension("act");
    fs::write(&input, source).expect("write fixture");
    input
}

fn check(label: &str, source: &str) -> Output {
    let input = write_source(label, source);
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", input.to_str().unwrap()])
        .output()
        .expect("start actus");
    let _ = fs::remove_file(input);
    output
}

/// Builds and runs `PRELUDE` followed by `source` on every back end that is
/// built in, and returns the back end, the output lines and the exit status of
/// each run.
fn run_on_every_backend(label: &str, source: &str) -> Vec<(String, Vec<String>, i32)> {
    let source = format!("{PRELUDE}{source}");
    let mut runs = Vec::new();
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let input = write_source(&format!("{label}-{backend}"), &source);
        let binary = input.with_extension("bin");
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
        let output = Command::new(&binary).output().expect("run the program");
        let lines = String::from_utf8_lossy(&output.stdout).lines().map(str::to_owned).collect();
        runs.push((backend.to_owned(), lines, output.status.code().unwrap_or(-1)));
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(binary);
    }
    assert!(!runs.is_empty(), "{label}: no back end is built in");
    runs
}

fn assert_output(label: &str, source: &str, expected: &[&str]) {
    for (backend, lines, status) in run_on_every_backend(label, source) {
        assert_eq!(lines, expected, "{label} on {backend}");
        assert_eq!(status, 0, "{label} on {backend}");
    }
}

/// REQ-DIAG-0007, REQ-DIAG-0009, BUG-0145
#[test]
fn check_rejects_an_if_argument_with_calls_and_says_how_to_bind_it_first() {
    let output = check("rejected", &format!("{PRELUDE}{IF_CALLS_ARGUMENT}"));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "must be rejected");
    assert!(stderr.contains("error[E1150]"), "{stderr}");
    assert!(stderr.contains("this `if` cannot be used as a value in an argument"), "{stderr}");
    assert!(stderr.contains("assign it to a binding first: `erg value = if ...;`"), "{stderr}");
    assert!(stderr.contains("actus explain E1150"), "{stderr}");
}

/// REQ-DIAG-0007, REQ-DIAG-0008, BUG-0145
#[test]
fn check_rejects_a_case_argument_and_names_the_case_form() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{ erg c: Int = 0; \
show(n: case c {{ 0 => 1, _ => 2, }}); return 0; }}"
    );
    let output = check("rejected-case", &source);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[E1150]"), "{stderr}");
    assert!(stderr.contains("`erg value = case ...;`"), "{stderr}");
}

/// REQ-DIAG-0007, REQ-DIAG-0010, BUG-0146
#[test]
fn check_rejects_a_branch_that_writes_an_outer_scalar_and_names_the_binding() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{ erg c: Int = 0; \
erg x: Int = if c == 0 {{ c = 5; 1 }} else {{ c = 7; 2 }}; show(n: x); return 0; }}"
    );
    let output = check("rejected-write", &source);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[E1150]"), "{stderr}");
    assert!(stderr.contains("writes `c`"), "{stderr}");
    assert!(stderr.contains("`if` statement"), "{stderr}");
}

/// REQ-CG-0009, BUG-0145
#[test]
fn the_untaken_branch_of_a_bound_if_value_is_never_evaluated() {
    assert_output(
        "untaken-calls",
        "verb main() -> Int { erg c: Int = 0; \
erg x: Int = if c == 0 { side(n: 1) } else { side(n: 2) }; show(n: x); return 0; }",
        &["1", "1"],
    );
    assert_output(
        "untaken-division",
        "verb main() -> Int { erg d: Int = 0; \
erg x: Int = if d != 0 { 10 / d } else { 4 }; show(n: x); return 0; }",
        &["4"],
    );
    assert_output(
        "untaken-index",
        "verb main() -> Int { erg xs: Array[Int, 2] = Array[Int, 2](); erg i: Int = 5; \
erg x: Int = if i < 2 { xs[i] } else { 6 }; show(n: x); return 0; }",
        &["6"],
    );
    assert_output(
        "untaken-overflow",
        "verb main() -> Int { erg m: Int = 2147483647; \
erg x: Int = if m < 2147483647 { m + 1 } else { m }; show(n: x); return 0; }",
        &["2147483647"],
    );
}

/// REQ-CG-0009, BUG-0145
#[test]
fn the_untaken_branch_of_an_operand_or_a_returned_if_value_is_never_evaluated() {
    assert_output(
        "operand-index",
        "verb main() -> Int { erg xs: Array[Int, 2] = Array[Int, 2](); erg i: Int = 5; \
erg x: Int = 1 + if i < 2 { xs[i] } else { 7 }; show(n: x); return 0; }",
        &["8"],
    );
    assert_output(
        "operand-calls",
        "verb main() -> Int { erg c: Int = 0; \
erg x: Int = 1 + if c == 0 { side(n: 1) } else { side(n: 2) }; show(n: x); return 0; }",
        &["1", "2"],
    );
    assert_output(
        "returned-division",
        "verb pick(erg d: Int) -> Int { return if d != 0 { 10 / d } else { 3 }; } \
verb main() -> Int { show(n: pick(d: 0)); return 0; }",
        &["3"],
    );
    assert_output(
        "returned-case",
        "verb pick(erg d: Int) -> Int { return case d { 0 => side(n: 1), _ => side(n: 2), }; } \
verb main() -> Int { show(n: pick(d: 0)); return 0; }",
        &["1", "1"],
    );
}

/// REQ-CG-0009, BUG-0145
#[test]
fn an_if_value_of_literals_and_binding_reads_is_correct_in_an_argument() {
    assert_output(
        "trivial-argument",
        "verb main() -> Int { erg c: Int = 0; erg i: Int = 9; \
show(n: if c == 0 { i } else { 2 }); show(n: if c != 0 { 1 } else { i }); return 0; }",
        &["9", "9"],
    );
}

/// REQ-CG-0010, BUG-0146
#[test]
fn the_statements_of_the_taken_branch_run_once_and_their_writes_are_visible() {
    assert_output(
        "case-writes",
        "verb main() -> Int { erg c: Int = 0; \
erg x: Int = case c { 0 => { c = 5; 1; }, _ => { c = 7; 2; }, }; show(n: x); show(n: c); \
return 0; }",
        &["1", "5"],
    );
    assert_output(
        "case-compound-operand",
        "verb main() -> Int { erg c: Int = 1; \
erg x: Int = 10 + case c { 1 => { c += 5; 1; }, _ => { c += 7; 2; }, }; show(n: x); show(n: c); \
return 0; }",
        &["11", "6"],
    );
    assert_output(
        "if-statements",
        "verb main() -> Int { erg c: Int = 0; erg t = P { x: 0, }; \
erg x: Int = if c == 0 { print(int: 50); t.x = 3; 1 } else { print(int: 60); t.x = 4; 2 }; \
show(n: x); show(n: t.x); return 0; }",
        &["50", "1", "3"],
    );
    assert_output(
        "returned-assignment",
        "verb pick(ins c: Int) -> Int { return if c == 0 { c = 5; 1 } else { c = 7; 2 }; } \
verb main() -> Int { erg c: Int = 0; erg x: Int = pick(c: ins c); show(n: x); show(n: c); \
return 0; }",
        &["1", "5"],
    );
}
