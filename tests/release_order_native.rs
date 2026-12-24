//! Where the releases of the short form of a conditional stand (ADR-0153): several owners in one
//! arm, whichever conditional asks for each of them, and an arm with a `?`, which is a statement
//! of the arm before the analysis writes the releases. The short form runs as the explicit form,
//! on every back end that is built in, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Token` prints its number when it is made, and the number below zero when it ends.
const VERBS: &str = r#"
struct Token { id: Int, erg bytes: Buffer, }
perform Drop for Token { verb drop(ins self: Token) { println(int: 0 - self.id); } }
verb made(erg n: Int) -> Token { println(int: n); return Token { id: n, bytes: Buffer[2], }; }
verb tried(erg n: Int) -> Result[Token, Int] { if n > 90 { return Err(n); } return Ok(made(n: n)); }
verb yes(erg n: Int) -> Result[Bool, Int] { if n > 90 { return Err(n); } return Ok(true); }
"#;

/// Runs `body` with `k` 1, 2 and 3 and prints 100 before each run.
fn assert_runs(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{VERBS}verb run(erg k: Int) -> Result[Int, Int] {{ {body} return Ok(0); }}\n\
         verb main() -> Int {{ for erg k: Int in 1..4 {{ println(int: 100); erg r = run(k: k); \
         case dat r {{ Result.Ok(v) => {{}}, Result.Err(e) => println(int: e), }}; }} return 0; }}\n"
    );
    assert_prints(&format!("release-order-{label}"), &source, expected);
}

fn both_forms(label: &str, short: &str, explicit: &str, expected: &str) {
    assert_runs(&format!("{label}-short"), short, expected);
    assert_runs(&format!("{label}-explicit"), explicit, expected);
}

/// Every arm of a chain ends another owner, so each arm releases two of the three: the last
/// declared first, also when one of them is released for the `if` and the other for the `else if`.
///
/// REQ-OWN-0111, REQ-OWN-0112
#[test]
fn an_else_if_chain_releases_the_last_declared_owner_first() {
    let owners = "erg a = made(n: 1); erg b = made(n: 2); erg c = made(n: 3);";
    both_forms(
        "statement",
        &format!(
            "{owners} if k == 1 {{ drop(a); }} else if k == 2 {{ drop(b); }} else {{ drop(c); }}"
        ),
        &format!(
            "{owners} if k == 1 {{ drop(a); drop(c); drop(b); }} \
             else if k == 2 {{ drop(b); drop(c); drop(a); }} else {{ drop(c); drop(b); drop(a); }}"
        ),
        "100 1 2 3 -1 -3 -2 100 1 2 3 -2 -3 -1 100 1 2 3 -3 -2 -1",
    );
    both_forms(
        "value",
        &format!("{owners} erg x = if k == 1 {{ c }} else if k == 2 {{ b }} else {{ a }};"),
        &format!(
            "{owners} erg x = if k == 1 {{ drop(b); drop(a); c }} \
             else if k == 2 {{ drop(c); drop(a); b }} else {{ drop(c); drop(b); a }};"
        ),
        "100 1 2 3 -2 -1 -3 100 1 2 3 -3 -1 -2 100 1 2 3 -3 -2 -1",
    );
}

/// An arm of a `case` ends in an `if`, and the `case` and the `if` each ask for a release in the
/// arms of the `if`.
///
/// REQ-OWN-0111, REQ-OWN-0112
#[test]
fn a_release_for_an_outer_conditional_joins_the_ones_of_an_inner_one() {
    let owners = "erg a = made(n: 1); erg b = made(n: 2); erg c = made(n: 3);";
    both_forms(
        "inner-if",
        &format!(
            "{owners} erg x = case k {{ 1 => b, _ => {{ if k == 2 {{ a; }} else {{ c; }} }}, }};"
        ),
        &format!(
            "{owners} erg x = case k {{ 1 => {{ drop(c); drop(a); b; }}, \
             _ => {{ if k == 2 {{ drop(c); drop(b); a; }} else {{ drop(b); drop(a); c; }} }}, }};"
        ),
        "100 1 2 3 -3 -1 -2 100 1 2 3 -3 -2 -1 100 1 2 3 -2 -1 -3",
    );
}

/// A `?` that is the value of an arm, or stands in it, is part of the value: the release stands
/// before all of it. The release ran after the `?`, so an owner that the operand of the `?` reads
/// was accepted where the explicit form is rejected.
///
/// REQ-OWN-0111, REQ-OWN-0112
#[test]
fn a_release_stands_before_a_try_that_is_the_value_of_the_arm() {
    for (label, value, held) in [
        (
            "try-case",
            "case k { 1 => a, _ => tried(n: k)?, }",
            "case k { 1 => a, _ => { drop(a); tried(n: k)?; }, }",
        ),
        (
            "try-if",
            "if k == 1 { a } else { tried(n: k)? }",
            "if k == 1 { a } else { drop(a); tried(n: k)? }",
        ),
        (
            "try-tail-if",
            "case k { 1 => a, _ => { if k == 2 { tried(n: 2)?; } else { tried(n: 3)?; } }, }",
            "case k { 1 => a, _ => { if k == 2 { drop(a); tried(n: 2)?; } else { drop(a); tried(n: 3)?; } }, }",
        ),
    ] {
        both_forms(
            label,
            &format!("erg a = made(n: 9); erg x = {value};"),
            &format!("erg a = made(n: 9); erg x = {held};"),
            "100 9 -9 100 9 -9 2 -2 100 9 -9 3 -3",
        );
    }
}

/// The arm of a `case` statement yields nothing, so the release stands behind a `?` that the arm
/// is, after the value of the `?` has ended; and an `else if` with a `?` in its condition is the
/// conditional it is, so the release stands before the owners that its arm declares end.
///
/// REQ-OWN-0111, REQ-OWN-0112, REQ-CLEAN-0083
#[test]
fn a_release_stands_behind_a_try_that_an_arm_discards() {
    both_forms(
        "discarded",
        "erg a = made(n: 9); case k { 1 => { drop(a); }, _ => tried(n: k)?, };",
        "erg a = made(n: 9); case k { 1 => { drop(a); }, _ => { tried(n: k)?; drop(a); }, };",
        "100 9 -9 100 9 2 -2 -9 100 9 3 -3 -9",
    );
    both_forms(
        "else-if",
        "erg a = made(n: 9); if k == 1 { drop(a); } else if yes(n: k)? { erg r = made(n: 7); }",
        "erg a = made(n: 9); if k == 1 { drop(a); } else if yes(n: k)? { erg r = made(n: 7); drop(a); } \
         else { drop(a); }",
        "100 9 -9 100 9 7 -9 -7 100 9 7 -9 -7",
    );
}
