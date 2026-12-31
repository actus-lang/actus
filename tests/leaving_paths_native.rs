//! A block that leaves the verb or the loop on every path takes no part in
//! what comes after it, whatever the last statement of it is: a `return`, a
//! conditional whose every arm leaves, a block, or a `loop` that no `break`
//! ends (ADR-0016, REQ-OWN-0097). Each program runs on every back end, under
//! valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

const DECLARATIONS: &str = "
struct T { n: Int, erg b: Buffer, }
verb mk(erg n: Int) -> T { return T { n: n, b: Buffer[n], }; }
";

/// Runs a verb with the owner `p`, of number 3, and `c` 1, 2 and 3, whose
/// statements are `body`.
fn assert_returns(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{DECLARATIONS}verb f(erg c: Int) -> Int {{ erg p = mk(n: 3); {body} }}
verb main() -> Int {{ for erg c in 1..4 {{ println(int: f(c: c)); }} return 0; }}"
    );
    checked_runs::assert_prints(&format!("leaving-paths-{label}"), &source, expected);
}

/// REQ-OWN-0097
#[test]
fn a_branch_that_leaves_on_every_path_is_not_joined() {
    for (label, leaves, expected) in [
        ("case", "case c { 1 => { return 10; }, _ => { return 20; }, };", "10 7 7"),
        ("block", "{ { return 10; } }", "10 7 7"),
        ("loop", "loop { c += 1; if c > 5 { return c; } }", "6 7 7"),
        ("if", "if p.n == 3 { return 10; } else { return 20; }", "10 7 7"),
        ("binding", "erg x = if p.n == 3 { return 10; } else { return 20; };", "10 7 7"),
        (
            "else-if",
            "if c == 5 { return 1; } else if p.n == 3 { return 10; } else { return 20; }",
            "10 7 7",
        ),
        ("nested", "loop { case c { 1 => { c = 4; continue; }, _ => { return c; }, }; }", "4 7 7"),
    ] {
        let body = format!("if c < 2 {{ {leaves} }} else {{ drop(p); }} return 7;");
        assert_returns(label, &body, expected);
    }
    assert_returns(
        "loop-exit",
        "loop { if c == 1 { case p.n { 1 => { break; }, _ => { return 5; }, }; } else { drop(p); return 6; } } return p.n;",
        "5 6 6",
    );
}

/// REQ-OWN-0097, REQ-CG-0011
#[test]
fn an_arm_that_leaves_on_every_path_yields_no_value() {
    for (label, body, expected) in [
        (
            "arm-if",
            "erg x = if c == 1 { if p.n == 3 { return 1; } else { return 2; } } else { 5 }; return x + p.n;",
            "1 8 8",
        ),
        (
            "arm-case",
            "erg x = if c == 1 { case p.n { 3 => { return 1; }, _ => { return 2; }, } } else { 5 }; return x + p.n;",
            "1 8 8",
        ),
        (
            "arm-loop",
            "erg x = if c == 1 { loop { c += 1; if c > 5 { return 8; } } } else { 5 }; return x + p.n;",
            "8 8 8",
        ),
        (
            "case-arm",
            "erg x = case c { 1 => { { return 1; } }, 2 => { if p.n == 3 { return 4; } else { return 5; } }, _ => 5, }; return x + p.n;",
            "1 4 8",
        ),
        ("argument", "println(int: if c == 1 { return 1; } else { return 2; });", "1 2 2"),
        ("operand", "return 3 + if c == 1 { return 1; } else { c };", "1 5 6"),
    ] {
        assert_returns(label, body, expected);
    }
}

/// REQ-OWN-0097
#[test]
fn a_verb_ends_with_a_statement_that_leaves() {
    for (label, body, expected) in [
        (
            "end-case",
            "if c == 1 { return 1; } else { case c { 2 => { return 2; }, _ => { return 4; }, }; }",
            "1 2 4",
        ),
        ("end-block", "{ { return c; } }", "1 2 3"),
        (
            "end-loop",
            "case c { 1 => { return 1; }, _ => { loop { c += 1; if c > 6 { return c; } } }, };",
            "1 7 7",
        ),
        ("end-binding", "erg x = if c == 1 { return 1; } else { return 2; };", "1 2 2"),
        (
            "end-else-if",
            "if c == 1 { return 1; } else if c == 2 { return 2; } else { return p.n; }",
            "1 2 3",
        ),
    ] {
        assert_returns(label, body, expected);
    }
}

/// An arm of a returned conditional ends with a conditional whose every arm leaves.
///
/// REQ-OWN-0097
#[test]
fn a_returned_arm_ends_with_a_conditional_that_leaves() {
    for (label, body, expected) in [
        (
            "return-if",
            "return if c < 3 { if c == 1 { return 5; } else { return 6; } } else { p.n };",
            "5 6 3",
        ),
        (
            "return-owner",
            "return if c < 3 { erg q = mk(n: 7); if c == 1 { return q.n; } else { return 6; } } else { 1 };",
            "7 6 1",
        ),
        (
            "return-else-if",
            "return if c == 1 { 4 } else if c == 2 { case c { 2 => { return 8; }, _ => { return 9; }, } } else { 1 };",
            "4 8 1",
        ),
        (
            "return-case",
            "return case c { 1 => { if c == 1 { return 5; } else { return 6; } }, _ => p.n, };",
            "5 3 3",
        ),
    ] {
        assert_returns(label, body, expected);
    }
    let operand = "verb f(erg c: Int) -> Bool { \
        return c < 3 && if c == 1 { return true; } else { return false; }; }
verb main() -> Int { for erg c in 1..4 { println(bool: f(c: c)); } return 0; }";
    checked_runs::assert_prints("leaving-paths-return-and", operand, "true false false");
}

/// An operator whose operand leaves computes nothing, whether its owner has a type or not.
/// REQ-CG-0051
#[test]
fn an_operator_whose_operand_leaves_computes_nothing() {
    for (label, body, expected) in [
        ("negated", "erg x = -(if c == 1 { return 1; } else { return p.n; }); return 9;", "1 3 3"),
        (
            "typed",
            "erg x: Int = -(if c == 1 { return 1; } else { return p.n; }); return 9;",
            "1 3 3",
        ),
        (
            "bits",
            "erg x = ~(case c { 1 => { return 1; }, _ => { return p.n; }, }); return 9;",
            "1 3 3",
        ),
    ] {
        assert_returns(label, body, expected);
    }
}
