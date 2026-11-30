//! Conditional values (ADR-0133, bugs #145, #146 and #147). These tests drive the
//! CLI. A conditional value is lowered with branches in every position: the
//! branch that is not taken takes no part (nothing it reads, divides, indexes
//! or prints happens), the statements of the taken branch run once with their
//! writes visible afterwards, and the operands of a statement are evaluated in
//! source order. Each program runs on every back end that is built in and
//! gives the output of the same program with the value bound first, which is
//! lowered with branches. A conditional value inside a branch of another one is
//! lowered in that branch (tests/conditional_values_cli/nested.rs); `E1150` is
//! retired.
#![cfg(unix)]

#[path = "conditional_values_cli/nested.rs"]
mod nested;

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
verb side(erg n: Int) -> Int { println(int: n); return n; } \
verb show(erg n: Int) { println(int: n); } ";

/// The locals every program body uses.
const LOCALS: &str = "erg c: Int = 0; erg i: Int = 1; erg d: Int = 0; \
erg xs: Array[Int, 2] = Array[Int, 2](); erg s = P { x: 0, }; ";

/// The conditional values of tests/semantic/conditional_values.rs, which
/// stage 1 rejected.
const CONDITIONALS: [(&str, &str); 6] = [
    ("case", "case c { 0 => 1, _ => 2, }"),
    ("calls", "if c == 0 { side(n: 1) } else { side(n: 2) }"),
    ("statements", "if c == 0 { println(int: 5); 1 } else { println(int: 6); 2 }"),
    ("index", "if i < 2 { xs[i] } else { 0 }"),
    ("division", "if d != 0 { 10 / d } else { 0 }"),
    ("arithmetic", "if c == 0 { c + 1 } else { 2 }"),
];

/// The positions of tests/semantic/conditional_values.rs: the conditional
/// stands where `{E}` is.
const POSITIONS: [(&str, &str); 11] = [
    ("argument", "show(n: {E});"),
    ("print", "println(int: {E});"),
    ("struct field", "erg t = P { x: {E}, }; show(n: t.x);"),
    ("enum payload", "erg o = Option[Int].Some({E}); drop(o);"),
    ("index", "erg v: Int = xs[{E}]; show(n: v);"),
    ("unary operand", "erg v: Int = -{E}; show(n: v);"),
    ("nested argument", "show(n: side(n: {E}));"),
    ("parenthesized argument", "show(n: ({E}));"),
    ("assignment", "erg x: Int = 0; x = {E}; show(n: x);"),
    ("compound assignment", "erg x: Int = 10; x += {E}; show(n: x);"),
    ("array store", "xs[0] = {E}; show(n: xs[0]);"),
];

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
erg x: Int = if c == 0 { println(int: 50); t.x = 3; 1 } else { println(int: 60); t.x = 4; 2 }; \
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

/// Runs `PRELUDE` and a `main` with `body` on every back end.
fn run_main(label: &str, body: &str) -> Vec<(String, Vec<String>, i32)> {
    run_on_every_backend(
        label,
        &format!("verb main() -> Int {{ {LOCALS}{body} show(n: c); return 0; }}"),
    )
}

/// REQ-CG-0009, REQ-CG-0010, REQ-CG-0011, BUG-0145
#[test]
fn a_conditional_value_in_every_position_does_what_binding_it_first_does() {
    for (conditional_label, conditional) in CONDITIONALS {
        for (position_label, position) in POSITIONS {
            let label = format!("{conditional_label}-{position_label}").replace(' ', "-");
            let direct = run_main(&label, &position.replace("{E}", conditional));
            let bound = run_main(
                &format!("{label}-bound"),
                &format!("erg w: Int = {conditional}; {}", position.replace("{E}", "w")),
            );
            for ((backend, lines, status), (_, expected, expected_status)) in
                direct.iter().zip(&bound)
            {
                assert_eq!(lines, expected, "{label} on {backend}");
                assert_eq!(status, expected_status, "{label} on {backend}");
                assert_eq!(*status, 0, "{label} on {backend}: the program must not trap");
            }
        }
    }
}

/// REQ-CG-0009, BUG-0145
#[test]
fn the_untaken_branch_of_an_argument_never_calls_prints_traps_or_overflows() {
    assert_output(
        "argument-calls",
        "verb main() -> Int { erg c: Int = 0; \
show(n: if c == 0 { side(n: 1) } else { side(n: 2) }); return 0; }",
        &["1", "1"],
    );
    assert_output(
        "argument-division",
        "verb main() -> Int { erg d: Int = 0; \
show(n: if d != 0 { 10 / d } else { 4 }); return 0; }",
        &["4"],
    );
    assert_output(
        "argument-index",
        "verb main() -> Int { erg xs: Array[Int, 2] = Array[Int, 2](); erg i: Int = 5; \
println(int: if i < 2 { xs[i] } else { 6 }); return 0; }",
        &["6"],
    );
    assert_output(
        "argument-overflow",
        "verb main() -> Int { erg m: Int = 2147483647; \
show(n: if m < 2147483647 { m + 1 } else { m }); return 0; }",
        &["2147483647"],
    );
    assert_output(
        "argument-case",
        "verb main() -> Int { erg c: Int = 0; \
show(n: case c { 0 => side(n: 7), _ => side(n: 8), }); return 0; }",
        &["7", "7"],
    );
}

/// REQ-CG-0009, BUG-0145
#[test]
fn the_arguments_of_a_call_are_evaluated_in_source_order() {
    assert_output(
        "order-arguments",
        "verb two(erg a: Int, erg n: Int) { println(int: a + n); } \
verb main() -> Int { erg c: Int = 0; \
two(a: side(n: 1), n: if c == 0 { side(n: 2) } else { side(n: 3) }); return 0; }",
        &["1", "2", "3"],
    );
    assert_output(
        "order-operands",
        "verb main() -> Int { erg c: Int = 0; \
erg x: Int = side(n: 10) + if c == 0 { side(n: 20) } else { side(n: 30) }; show(n: x); \
return 0; }",
        &["10", "20", "30"],
    );
}

/// REQ-CG-0009, BUG-0145
#[test]
fn a_conditional_in_the_right_operand_of_and_or_or_runs_only_when_the_left_does_not_decide() {
    assert_output(
        "short-circuit",
        "verb main() -> Int { erg c: Int = 0; \
erg a: Bool = c != 0 && if side(n: 100) == 100 { side(n: 101) == 101 } else { false }; \
erg b: Bool = c == 0 || if side(n: 200) == 200 { side(n: 201) == 201 } else { false }; \
erg e: Bool = c != 0 || if side(n: 300) == 300 { side(n: 301) == 301 } else { false }; \
if c == 0 && if side(n: 400) == 400 { side(n: 401) == 401 } else { false } { show(n: 1); } \
if a || b { show(n: 2); } if e { show(n: 3); } return 0; }",
        &["300", "301", "400", "401", "1", "2", "3"],
    );
}

/// REQ-CG-0009, REQ-CG-0011, BUG-0145
#[test]
fn the_program_that_check_rejected_for_a_conditional_inside_a_branch_runs_correctly() {
    assert_output(
        "former-rejected-nested",
        "verb main() -> Int { erg c: Int = 0; erg x: Int = if c == 0 { \
if c == 0 { side(n: 1) } else { side(n: 2) } } else { 3 }; show(n: x); return 0; }",
        &["1", "1"],
    );
    let output = check(
        "accepted-nested",
        &format!(
            "{PRELUDE}verb main() -> Int {{ erg c: Int = 0; erg x: Int = if c == 0 {{ \
if c == 0 {{ side(n: 1) }} else {{ side(n: 2) }} }} else {{ 3 }}; show(n: x); return 0; }}"
        ),
    );
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// REQ-CG-0011, BUG-0145
#[test]
fn explain_reports_the_code_of_the_retired_rejection_as_retired() {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["explain", "E1150"])
        .output()
        .expect("start actus");
    let text = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("`E1150` is a retired code"), "{text}");
}

/// The program of one integer type and one form of conditional value: the
/// conditional stands as an argument, an operand of `k + ..`, a struct field,
/// an enum payload, the value of a `return` and, for an index type, an index.
fn typed_program(integer: &str, suffix: &str, conditional: &str, index: bool) -> String {
    let index = if index {
        format!(
            "erg xs: Array[Int, 8] = Array[Int, 8](); erg v: Int = xs[{conditional}]; println(int: v); "
        )
    } else {
        String::new()
    };
    format!(
        "struct W {{ x: {integer}, }} \
verb side_t(erg n: {integer}) -> {integer} {{ println(int: 100); return n; }} \
verb show_t(erg n: {integer}) {{ println(int: n); }} \
verb give(erg c: Int) -> {integer} {{ return {conditional}; }} \
verb main() -> Int {{ erg c: Int = 0; erg k: {integer} = 5{suffix}; \
show_t(n: {conditional}); show_t(n: k + {conditional}); \
erg w = W {{ x: {conditional}, }}; show_t(n: w.x); \
erg o = Option[{integer}].Some({conditional}); drop(o); {index}\
show_t(n: give(c: 0)); return 0; }}"
    )
}

/// REQ-CG-0011, BUG-0145
#[test]
fn a_conditional_value_takes_the_integer_type_of_its_position() {
    for (integer, suffix) in [
        ("u8", "u8"),
        ("u16", "u16"),
        ("i32", "i32"),
        ("u32", "u32"),
        ("i64", "i64"),
        ("Usize", ""),
    ] {
        let side = |value: u8| format!("side_t(n: {value}{suffix})");
        for (label, then_branch, else_branch, expected) in [
            ("literal-then", "3".to_owned(), side(4), vec!["3", "8", "3", "3"]),
            (
                "literal-else",
                side(1),
                "2".to_owned(),
                vec!["100", "1", "100", "6", "100", "1", "100", "100", "1"],
            ),
            (
                "literals-and-print",
                "{ println(int: 5); 3 }".to_owned(),
                "4".to_owned(),
                vec!["5", "3", "5", "8", "5", "3", "5", "5", "3"],
            ),
        ] {
            let then_branch = if then_branch.starts_with('{') {
                then_branch
            } else {
                format!("{{ {then_branch} }}")
            };
            let conditional = format!("if c == 0 {then_branch} else {{ {else_branch} }}");
            let source = typed_program(integer, suffix, &conditional, false);
            assert_output(&format!("typed-{integer}-{label}"), &source, &expected);
        }
    }
}

/// REQ-CG-0011, BUG-0145
#[test]
fn a_conditional_value_with_literals_is_an_index_of_the_index_type() {
    for (integer, suffix) in [("u32", "u32"), ("Usize", "")] {
        let conditional = "if c == 0 { println(int: 5); 3 } else { 4 }";
        let source = typed_program(integer, suffix, conditional, true);
        assert_output(
            &format!("typed-index-{integer}"),
            &source,
            &["5", "3", "5", "8", "5", "3", "5", "5", "0", "5", "3"],
        );
    }
}

/// REQ-CG-0011, BUG-0145
#[test]
fn a_case_value_of_literals_takes_the_integer_type_of_its_position() {
    for (integer, suffix) in [
        ("u8", "u8"),
        ("u16", "u16"),
        ("i32", "i32"),
        ("u32", "u32"),
        ("i64", "i64"),
        ("Usize", ""),
    ] {
        let source = typed_program(integer, suffix, "case c { 0 => 3, _ => 4, }", false);
        assert_output(&format!("typed-{integer}-case"), &source, &["3", "8", "3", "3"]);
    }
}

/// The verb that the `ins` writes of the programs below call.
const BUMP: &str = "verb bump(ins slot: Int, erg n: Int) { slot += n; } ";

/// The ways a branch writes the scalar `c`: the statement of the first branch,
/// the statement of the second branch, the value `c` starts with and the value
/// it has afterwards when the first and when the second branch is taken.
const WRITES: [(&str, &str, &str, i32, [i32; 2]); 3] = [
    ("assignment", "c = 5;", "c = 7;", 0, [5, 7]),
    ("compound assignment", "c += 5;", "c += 7;", 10, [15, 17]),
    ("loan", "bump(slot: ins c, n: 5);", "bump(slot: ins c, n: 7);", 0, [5, 7]),
];

/// Runs `main` with `body` after the locals `k` (1 takes the first branch of
/// every conditional below, 2 the second) and `c`, and `extra` verbs before it.
fn assert_writes(label: &str, extra: &str, body: &str, expected: &[&str]) {
    assert_output(
        label,
        &format!("{BUMP}{extra}verb main() -> Int {{ {body} return 0; }}"),
        expected,
    );
}

fn number(value: i32) -> String {
    value.to_string()
}

/// REQ-CG-0010, BUG-0146
#[test]
fn the_program_that_stage_one_rejected_for_an_outer_write_runs_correctly() {
    let program = "erg c: Int = 0; \
erg x: Int = if c == 0 { c = 5; 1 } else { c = 7; 2 }; show(n: x);";
    assert_output(
        "former-rejected-write",
        &format!("verb main() -> Int {{ {program} return 0; }}"),
        &["1"],
    );
    assert_output(
        "former-rejected-write-state",
        &format!("verb main() -> Int {{ {program} show(n: c); return 0; }}"),
        &["1", "5"],
    );
}

/// REQ-CG-0010, BUG-0146
#[test]
fn a_bound_if_value_leaves_the_scalar_its_taken_branch_wrote() {
    for (write, first, second, start, after) in WRITES {
        for (k, value) in [(1, 1), (2, 2)] {
            let body = format!(
                "erg k: Int = {k}; erg c: Int = {start}; \
erg x: Int = if k == 1 {{ {first} 1 }} else {{ {second} 2 }}; show(n: c); show(n: x);"
            );
            let expected = [number(after[k - 1]), number(value)];
            let expected = expected.each_ref().map(String::as_str);
            assert_writes(&format!("bound-{write}-{k}"), "", &body, &expected);
        }
    }
}

/// REQ-CG-0010, BUG-0146
#[test]
fn an_if_value_argument_leaves_the_scalar_its_taken_branch_wrote() {
    for (write, first, second, start, after) in WRITES {
        for (k, value) in [(1, 1), (2, 2)] {
            let body = format!(
                "erg k: Int = {k}; erg c: Int = {start}; \
show(n: if k == 1 {{ {first} 1 }} else {{ {second} 2 }}); show(n: c);"
            );
            let expected = [number(value), number(after[k - 1])];
            let expected = expected.each_ref().map(String::as_str);
            assert_writes(&format!("argument-{write}-{k}"), "", &body, &expected);
        }
    }
}

/// REQ-CG-0010, BUG-0146
#[test]
fn an_if_value_operand_and_assigned_value_leave_the_scalar_the_taken_branch_wrote() {
    for (write, first, second, start, after) in WRITES {
        for (k, value) in [(1, 1), (2, 2)] {
            let body = format!(
                "erg k: Int = {k}; erg c: Int = {start}; \
erg x: Int = 10 + if k == 1 {{ {first} 1 }} else {{ {second} 2 }}; show(n: c); show(n: x); \
erg y: Int = 0; c = {start}; y = if k == 1 {{ {first} 1 }} else {{ {second} 2 }}; \
show(n: c); show(n: y);"
            );
            let expected =
                [number(after[k - 1]), number(10 + value), number(after[k - 1]), number(value)];
            let expected = expected.each_ref().map(String::as_str);
            assert_writes(&format!("operand-{write}-{k}"), "", &body, &expected);
        }
    }
}

/// REQ-CG-0010, BUG-0146
#[test]
fn a_returned_if_value_leaves_the_scalar_it_lends_as_the_taken_branch_wrote_it() {
    for (write, first, second, start, after) in WRITES {
        for (k, value) in [(1, 1), (2, 2)] {
            let pick = format!(
                "verb pick(ins c: Int, erg k: Int) -> Int {{ \
return if k == 1 {{ {first} 1 }} else {{ {second} 2 }}; }} "
            );
            let body = format!(
                "erg c: Int = {start}; erg r: Int = pick(c: ins c, k: {k}); show(n: c); show(n: r);"
            );
            let expected = [number(after[k - 1]), number(value)];
            let expected = expected.each_ref().map(String::as_str);
            assert_writes(&format!("returned-{write}-{k}"), &pick, &body, &expected);
        }
    }
}

/// REQ-CG-0010, BUG-0146
#[test]
fn an_else_if_chain_value_leaves_the_state_of_the_arm_that_was_taken() {
    for (k, c, x) in [(1, 1, 1), (2, 12, 2), (3, 13, 3), (4, 0, 4)] {
        let body = format!(
            "erg k: Int = {k}; erg c: Int = 0; erg d: Int = 0; \
erg x: Int = if k == 1 {{ c = 1; 1 }} else if k == 2 {{ c += 12; 2 }} \
else if k == 3 {{ bump(slot: ins c, n: 13); 3 }} else {{ d = 4; 4 }}; \
show(n: c); show(n: d); show(n: x);"
        );
        let d = if k == 4 { 4 } else { 0 };
        let expected = [number(c), number(d), number(x)];
        let expected = expected.each_ref().map(String::as_str);
        assert_writes(&format!("else-if-{k}"), "", &body, &expected);
    }
}

/// REQ-CG-0010, BUG-0146
#[test]
fn an_if_value_that_writes_two_scalars_and_a_bool_merges_each_of_them() {
    for (k, a, b, flag) in [(1, 10, 7, 1), (2, 20, 2, 0)] {
        let body = format!(
            "erg k: Int = {k}; erg a: Int = 1; erg b: Int = 2; erg f: Bool = false; \
erg x: Int = if k == 1 {{ a = 10; b += 5; f = true; 1 }} else {{ a = 20; 2 }}; \
show(n: a); show(n: b); show(n: if f {{ 1 }} else {{ 0 }}); show(n: x);"
        );
        let expected = [number(a), number(b), number(flag), number(k)];
        let expected = expected.each_ref().map(String::as_str);
        assert_writes(&format!("two-scalars-{k}"), "", &body, &expected);
    }
}

/// REQ-CG-0010, BUG-0146
#[test]
fn an_if_value_in_a_condition_or_a_loop_body_leaves_the_state_of_the_taken_branch() {
    assert_writes(
        "condition",
        "",
        "erg c: Int = 0; erg k: Int = 1; \
if (if k == 1 { c = 5; true } else { c = 7; false }) { show(n: c); } show(n: c);",
        &["5", "5"],
    );
    assert_writes(
        "and-runs",
        "",
        "erg c: Int = 0; erg k: Int = 1; \
if k == 1 && (if k == 1 { c = 5; true } else { c = 7; false }) { show(n: 1); } show(n: c);",
        &["1", "5"],
    );
    assert_writes(
        "and-skipped",
        "",
        "erg c: Int = 0; erg k: Int = 2; \
if k == 1 && (if k == 1 { c = 5; true } else { c = 7; false }) { show(n: 1); } show(n: c);",
        &["0"],
    );
    assert_writes(
        "loop-body",
        "",
        "erg c: Int = 0; erg n: Int = 0; loop { n += 1; \
erg x: Int = if n == 2 { c += 10; 1 } else { bump(slot: ins c, n: 1); 2 }; \
if n == 4 { break; } } show(n: c); show(n: n);",
        &["13", "4"],
    );
}

/// REQ-CG-0010, BUG-0147
#[test]
fn an_ins_loan_of_a_scalar_in_a_branch_of_an_if_statement_is_seen_after_it() {
    for (k, c, v) in [(0, 5, 1), (1, 6, 2)] {
        let body = format!(
            "erg c: Int = {k}; erg v: Int = 0; \
if c == 0 {{ bump(slot: ins c, n: 5); v = 1; }} else {{ bump(slot: ins c, n: 5); v = 2; }} \
show(n: c); show(n: v);"
        );
        let expected = [number(c), number(v)];
        let expected = expected.each_ref().map(String::as_str);
        assert_writes(&format!("statement-loan-{k}"), "", &body, &expected);
    }
    assert_writes(
        "statement-loan-first",
        "",
        "erg c: Int = 0; erg v: Int = 0; \
if c == 0 { bump(slot: ins c, n: 5); v = 1; } else { v = 2; } show(n: c); show(n: v);",
        &["5", "1"],
    );
    assert_writes(
        "statement-loan-second",
        "",
        "erg c: Int = 1; erg v: Int = 0; \
if c == 0 { v = 1; } else { bump(slot: ins c, n: 5); v = 2; } show(n: c); show(n: v);",
        &["6", "2"],
    );
    assert_writes(
        "statement-loan-without-else",
        "",
        "erg c: Int = 0; if c == 0 { bump(slot: ins c, n: 5); } show(n: c);",
        &["5"],
    );
}

/// REQ-CG-0010, BUG-0147
#[test]
fn an_ins_loan_in_an_else_if_arm_a_loop_or_a_case_arm_is_seen_after_it() {
    for (k, c) in [(1, 1), (2, 4), (3, 6)] {
        let body = format!(
            "erg k: Int = {k}; erg c: Int = 0; \
if k == 1 {{ c = 1; }} else if k == 2 {{ bump(slot: ins c, n: 4); }} else {{ c += 6; }} \
show(n: c);"
        );
        assert_writes(&format!("else-if-statement-{k}"), "", &body, &[&number(c)]);
    }
    assert_writes(
        "loan-in-loop-if",
        "",
        "erg c: Int = 0; erg n: Int = 0; loop { n += 1; \
if n == 2 { bump(slot: ins c, n: 5); } if n == 3 { break; } } show(n: c); show(n: n);",
        &["5", "3"],
    );
    for (k, c, v) in [(1, 5, 1), (2, 6, 2)] {
        let body = format!(
            "erg c: Int = 0; erg k: Int = {k}; erg v: Int = 0; \
erg r: Int = case k {{ 1 => {{ bump(slot: ins c, n: 5); v = 1; 0; }}, \
_ => {{ bump(slot: ins c, n: 6); v = 2; 0; }}, }}; show(n: c); show(n: v);"
        );
        let expected = [number(c), number(v)];
        let expected = expected.each_ref().map(String::as_str);
        assert_writes(&format!("case-loan-{k}"), "", &body, &expected);
    }
}
