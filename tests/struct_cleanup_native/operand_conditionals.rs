//! A conditional that stands as an operand (BUG-0287, ADR-0153): the condition of an `if` or
//! of an `else if`, the subject of a `case` statement, an index, an operand of an operator, a
//! condition in a loop, and a value that an expression statement builds. An owner that an arm
//! yields there is handed over, and the short form releases it before the value of the other
//! arm. Each program runs on every back end, and valgrind shows that every owner is released
//! exactly once: nothing leaks and nothing is freed twice.

use super::harness::{BACKENDS_BUILT, PRELUDE, run_on_every_backend};

const VERBS: &str = "struct Box2 { erg h: Guarded, n: Int, } enum Wrap { Full(Guarded), Empty, } \
verb mk(erg n: Int) -> Guarded { return Guarded { buf: Buffer[8], id: n, }; } \
verb same(dat g: Guarded) -> Guarded { return g; } \
verb say(erg n: Int) -> Int { println(int: n); return n; } ";

/// Runs `f`, a verb that is handed the guarded buffers `p` (41 and 42) and `q` (51 and 52) and
/// the number `k` (1 and 2), with the body `body`. A guarded buffer prints its id when it is
/// released, and `9` is printed after each call.
fn ran(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{PRELUDE}{VERBS}verb f(dat p: Guarded, dat q: Guarded, erg k: Int) -> Int {{ {body} \
         return 0; }} verb main() -> Int {{ for erg k in 1..3 {{ \
         erg r = f(p: mk(n: 40 + k), q: mk(n: 50 + k), k: k); println(int: 9); }} return 5; }}"
    );
    assert_eq!(run_on_every_backend(label, &source, expected, 5), BACKENDS_BUILT);
}

/// The statements in which `value`, a guarded buffer, stands as an operand, each with what it
/// prints once the value is built and released.
fn operand_places(value: &str) -> Vec<(&'static str, String)> {
    let boxed = format!("(Box2 {{ h: {value}, n: 1, }})");
    vec![
        ("if-condition", format!("if {boxed}.n == 1 {{ println(int: 55); }}")),
        (
            "else-if-condition",
            format!("if k == 7 {{ drop(p); }} else if {boxed}.n == 1 {{ println(int: 55); }}"),
        ),
        ("case-subject", format!("case {boxed}.n {{ 1 => {{ println(int: 55); }}, _ => {{}}, }};")),
        (
            "index",
            format!(
                "erg cells: Array[Int, 4] = Array[Int, 4](); \
                 if cells[{boxed}.n] == 0 {{ println(int: 55); }}"
            ),
        ),
        ("operand", format!("if 0 - {boxed}.n < 0 {{ println(int: 55); }}")),
        ("loop-condition", format!("loop {{ if {boxed}.n == 1 {{ println(int: 55); }} break; }}")),
        ("statement-payload", format!("Wrap.Full({value}); println(int: 55);")),
    ]
}

/// Runs every operand place with the conditional `value`; each call prints `first` for `k`
/// equal to 1 and `second` for `k` equal to 2 before `55`, and `q` is released where `f` ends.
fn every_place(label: &str, value: &str, first: &str, second: &str) {
    for (place, statement) in operand_places(value) {
        let expected = format!("{first}55\n51\n9\n{second}55\n52\n9\n");
        ran(&format!("{label}-{place}"), &statement, &expected);
    }
}

/// One arm yields the owner and the other a fresh value, in arms written as one expression: the
/// value built from the arm releases the owner once, and the other path releases it before it
/// makes the fresh value.
/// BUG-0287, REQ-OWN-0017, REQ-TYPE-0019, REQ-OWN-0111
#[test]
fn an_owner_that_an_expression_arm_of_an_operand_yields_is_released_once() {
    every_place("case-expression-arm", "case k { 1 => p, _ => mk(n: 5), }", "41\n", "42\n5\n");
    every_place("if-arm", "if k == 1 { p } else { mk(n: 5) }", "41\n", "42\n5\n");
}

/// The same with arms that are blocks.
/// BUG-0287, REQ-OWN-0017, REQ-TYPE-0019, REQ-OWN-0111
#[test]
fn an_owner_that_a_block_arm_of_an_operand_yields_is_released_once() {
    every_place(
        "case-block-arm",
        "case k { 1 => { println(int: 7); p; }, _ => { println(int: 8); mk(n: 5); }, }",
        "7\n41\n",
        "8\n42\n5\n",
    );
    every_place(
        "if-block-arm",
        "if k == 1 { println(int: 7); p } else { println(int: 8); mk(n: 5) }",
        "7\n41\n",
        "8\n42\n5\n",
    );
}

/// Both arms yield the owner: it is handed over on every path and released once, by the value
/// that was built from it.
/// BUG-0287, REQ-OWN-0017, REQ-TYPE-0019
#[test]
fn an_owner_that_both_arms_of_an_operand_yield_is_released_once() {
    every_place("case-both-arms", "case k { 1 => p, _ => p, }", "41\n", "42\n");
    every_place(
        "case-both-block-arms",
        "case k { 1 => { println(int: 7); p; }, _ => { p; }, }",
        "7\n41\n",
        "42\n",
    );
    every_place("if-both-arms", "if k == 1 { p } else { p }", "41\n", "42\n");
}

/// A name and the statement in which a value, a number, stands as an operand.
type Place = (&'static str, fn(&str) -> String);

/// The short form of a conditional with block arms that stands as an operand, and its explicit
/// form: both build, and run with one output. The owner that one arm hands over is released on
/// the other path before the value of the arm.
/// BUG-0287, REQ-OWN-0111, REQ-OWN-0112, REQ-OWN-0113
#[test]
fn the_short_form_of_an_operand_runs_as_its_explicit_form() {
    let places: [Place; 6] = [
        ("if-condition", |value| format!("if ({value}) == 1 {{ println(int: 55); }}")),
        ("else-if-condition", |value| {
            format!("if k == 7 {{ drop(p); }} else if ({value}) == 1 {{ println(int: 55); }}")
        }),
        ("case-subject", |value| {
            format!("case ({value}) {{ 1 => {{ println(int: 55); }}, _ => {{}}, }};")
        }),
        ("index", |value| {
            format!(
                "erg cells: Array[Int, 4] = Array[Int, 4](); \
                 if cells[{value}] == 0 {{ println(int: 1); }}"
            )
        }),
        ("operand", |value| format!("if 0 - ({value}) == 0 - 1 {{ println(int: 55); }}")),
        ("loop-condition", |value| {
            format!("loop {{ if ({value}) == 1 {{ println(int: 55); }} break; }}")
        }),
    ];
    let short = "case k { 1 => { drop_guarded(g: dat p); 1; }, _ => { say(n: 2); }, }";
    let explicit = "case k { 1 => { drop_guarded(g: dat p); 1; }, _ => { drop(p); say(n: 2); }, }";
    for (place, statement) in places {
        let expected = match place {
            "index" => "41\n1\n51\n9\n42\n2\n1\n52\n9\n",
            _ => "41\n55\n51\n9\n42\n2\n52\n9\n",
        };
        ran(&format!("short-{place}"), &statement(short), expected);
        ran(&format!("explicit-{place}"), &statement(explicit), expected);
    }
    // The value of the arm is read from another owner after the release.
    let short = "if (case k { 1 => { erg t = same(g: dat p); t.id; }, _ => { q.id; }, }) == 41 \
                 { println(int: 55); }";
    let explicit = "if (case k { 1 => { erg t = same(g: dat p); t.id; }, \
                    _ => { drop(p); q.id; }, }) == 41 { println(int: 55); }";
    for (label, body) in [("short-read", short), ("explicit-read", explicit)] {
        ran(label, body, "41\n55\n51\n9\n42\n52\n9\n");
    }
}

/// A `case` statement whose arms are written as one expression releases the owner after the
/// expression of the arm that still holds it, as the block spelling does.
/// REQ-OWN-0111, REQ-OWN-0112
#[test]
fn an_expression_arm_of_a_case_statement_is_released_after_its_expression() {
    let expected = "41\n51\n9\n42\n42\n52\n9\n";
    for (label, body) in [
        ("expression-arms", "case k { 1 => drop_guarded(g: dat p), _ => println(int: p.id), };"),
        (
            "block-arms",
            "case k { 1 => { drop_guarded(g: dat p); }, _ => { println(int: p.id); }, };",
        ),
        (
            "explicit-arms",
            "case k { 1 => drop_guarded(g: dat p), _ => { println(int: p.id); drop(p); }, };",
        ),
    ] {
        ran(label, body, expected);
    }
}
