//! What a branch, a loop or a condition leaves a participant in is what the
//! statements after it see (ADR-0133, REQ-CG-0010; ADR-0052, REQ-CG-0023).
//! Each program runs on every back end that is built in, under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const VERBS: &str = r#"
struct S { b: Buffer, n: Int, }
verb poke(ins s: S) { s.n += 1; return; }
verb bump(ins x: Int) -> Int { x += 5; return x + 0; }
verb id(erg n: Int) -> Int { return n; }
verb load(erg n: Int) -> Result[Int, Int] { if n > 100 { return Err(n); } return Ok(n); }
verb summed(erg c: Int) -> Result[Int, Int] {
    erg s = S { b: Buffer[3], n: 1, };
    erg y = if c == 1 { load(n: 4)? } else { 3 };
    for erg i: Int in 0..2 { poke(s: ins s); y += s.n; }
    return Ok(y * 10 + s.n);
}
"#;

fn assert_main(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{VERBS}\nverb main() -> Int {{ erg c = 1; erg x = 1; erg y = 1; erg k = 0; \
         erg s = S {{ b: Buffer[3], n: 1, }}; {body} return 0; }}\n"
    );
    assert_prints(&format!("state-{label}"), &source, expected);
}

/// REQ-CG-0023, REQ-CG-0010
#[test]
fn a_participant_lent_in_a_loop_inside_an_arm_is_used_after_it() {
    for (label, body, expected) in [
        ("if", "if c == 1 { for erg i: Int in 0..2 { poke(s: ins s); } } println(int: s.n);", "3"),
        (
            "case",
            "case c { 1 => { for erg i: Int in 0..2 { poke(s: ins s); } }, _ => { poke(s: ins s); }, }; println(int: s.n);",
            "3",
        ),
        (
            "value",
            "erg z = if c == 1 { for erg i: Int in 0..2 { poke(s: ins s); } 5 } else { 3 }; \
println(int: s.n); println(int: z);",
            "3 5",
        ),
        (
            "case-value",
            "erg z = case c { 1 => { loop { k += 1; if k > 3 { break; } poke(s: ins s); } k; }, _ => 3, }; \
println(int: s.n); println(int: z);",
            "4 4",
        ),
        (
            "replaced",
            "for erg i: Int in 0..3 { if i == 1 { for erg j: Int in 0..2 { poke(s: ins s); \
s = S { b: Buffer[4], n: s.n * 2, }; y += 1; } } else { y += 10; } } println(int: s.n); println(int: y);",
            "10 23",
        ),
        (
            "try",
            "erg r = summed(c: 1); println(int: case dat r { Result.Ok(v) => v, Result.Err(e) => e, });",
            "93",
        ),
    ] {
        assert_main(label, body, expected);
    }
}

/// REQ-CG-0010, REQ-CG-0023
#[test]
fn a_loop_carries_what_a_conditional_in_an_expression_assigns() {
    for (label, body, expected) in [
        (
            "argument",
            "for erg i: Int in 0..3 { println(int: id(n: if c == 1 { x += 5; x } else { 2 })); } println(int: x);",
            "6 11 16 16",
        ),
        (
            "operand",
            "loop { k += 1; if k > 2 { break; } println(int: id(n: 1) + (if c == 1 { x += 5; x } else { 2 })); } \
println(int: x);",
            "7 12 11",
        ),
        (
            "condition",
            "loop { if bump(x: ins x) > 20 && bump(x: ins x) > 2 { break; } } println(int: x);",
            "26",
        ),
        (
            "target",
            "erg a = Array[Int, 4](); for erg i: Int in 1..4 { a[if c == 1 { x += 1; i } else { 0 }] = x; } \
println(int: a[1] * 100 + a[2] * 10 + a[3]); println(int: x);",
            "234 4",
        ),
    ] {
        assert_main(&format!("loop-{label}"), body, expected);
    }
}

/// REQ-CG-0010
#[test]
fn the_branches_start_from_the_state_that_the_condition_leaves() {
    for (label, body, expected) in [
        ("if", "if bump(x: ins x) > 100 { x = 0; } println(int: x);", "6"),
        (
            "else",
            "if bump(x: ins x) > 100 { x = 0; } else { println(int: x); x += 1; } println(int: x);",
            "6 7",
        ),
        (
            "else-if",
            "if x > 5 { println(int: 0); } else if bump(x: ins x) > 300 { x = 4; } else { println(int: x); } println(int: x);",
            "6 6",
        ),
        (
            "case",
            "case bump(x: ins x) { 6 => { x += 1; }, _ => { x = 9; }, }; println(int: x);",
            "7",
        ),
        (
            "value",
            "erg z = if bump(x: ins x) > 300 { x = 4; x } else { x + 1 }; println(int: x); println(int: z);",
            "6 7",
        ),
    ] {
        assert_main(&format!("condition-{label}"), body, expected);
    }
}

/// REQ-CG-0010
#[test]
fn the_branches_of_an_else_if_chain_write_different_participants() {
    for (label, body, expected) in [
        (
            "three",
            "c = 2; if c == 1 { y = 2; } else if c == 2 { x = 3; } else { x = 4; } println(int: x * 10 + y);",
            "31",
        ),
        (
            "four",
            "c = 4; if c == 1 { y = 2; } else if c == 2 { x = 3; y = 7; } else if c == 4 { k = 4; } println(int: x * 100 + y * 10 + k);",
            "114",
        ),
        (
            "none",
            "c = 9; if c == 1 { y = 2; } else if c == 2 { x = 3; } println(int: x * 10 + y);",
            "11",
        ),
        (
            "owner",
            "c = 2; if c == 1 { x = 2; } else if c == 2 { s = S { b: Buffer[5], n: 7, }; } println(int: s.n + x);",
            "8",
        ),
    ] {
        assert_main(&format!("chain-{label}"), body, expected);
    }
}

/// A statement without an `else` in the arm of a `case`, in an `if` of a loop: what the arm only
/// reads is, after the `case`, what it was before it, whichever arm was taken.
///
/// REQ-CG-0010, REQ-CG-0023
#[test]
fn what_an_arm_only_passes_on_is_unchanged_after_the_case() {
    let arm = |before: &str, after: &str| {
        format!(
            "{VERBS}
struct Pair {{ n: Int, m: Int, }}
verb run(erg c: Int, erg k: Int, abs o: Option[Int]) -> Int {{
    erg h = Pair {{ n: 1, m: 2, }};
    for erg z in 0..3 {{
        if k <= 2 {{
            {before}
            case abs o {{
                Option.Some(x) => {{ println(int: x + k); }},
                Option.None => {{ if c == 2 {{ println(int: 7); }} h = Pair {{ n: h.n + 3, m: 4, }}; }},
            }};
            {after}
            k += 1;
        }}
    }}
    return k * 100 + h.n;
}}
verb main() -> Int {{
    erg none = Option[Int].None; erg some = Option[Int].Some(5);
    for erg c in 1..3 {{ println(int: run(c: c, k: 1, o: abs none)); println(int: run(c: c, k: 2, o: abs some)); }}
    return 0;
}}
"
        )
    };
    let wait = "case c { 1 => { if k == 9 { println(int: 8); } }, _ => { if k == 9 { println(int: 9); } }, };";
    for (before, after) in [("", ""), (wait, ""), ("", wait), (wait, wait)] {
        assert_prints("state-arm", &arm(before, after), "307 7 301 7 7 307 7 301");
    }
}
