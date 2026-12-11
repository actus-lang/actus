//! A conditional value inside a branch of another conditional value (ADR-0133,
//! stage 4 of bug #145). The branches of a conditional value are blocks: the
//! inner conditional is bound in the branch that holds it and lowered with
//! branches of its own, so it acts only when that branch is taken. Each
//! program runs on every back end that is built in.

use super::*;

/// Runs `body` as the body of `main` after `LOCALS` and expects `expected`.
fn assert_main(label: &str, body: &str, expected: &[&str]) {
    assert_output(
        label,
        &format!("{BUMP}verb main() -> Int {{ {LOCALS}{body} return 0; }}"),
        expected,
    );
}

/// REQ-CG-0009, REQ-CG-0011, BUG-0145
#[test]
fn an_if_inside_an_if_branch_runs_only_the_taken_branch_of_each() {
    assert_main(
        "nested-if-in-if",
        "erg x: Int = if c == 0 { if d == 0 { side(n: 1) } else { side(n: 2) } } \
else { if d == 0 { side(n: 3) } else { side(n: 4) } }; show(n: x);",
        &["1", "1"],
    );
    assert_main(
        "nested-if-three-levels",
        "erg x: Int = if c == 0 { if d == 0 { if i == 1 { side(n: 1) } else { side(n: 2) } } \
else { side(n: 3) } } else { side(n: 4) }; show(n: x);",
        &["1", "1"],
    );
}

/// REQ-CG-0009, REQ-CG-0011, BUG-0145
#[test]
fn the_untaken_nested_branches_never_trap() {
    assert_main(
        "nested-untaken-traps",
        "erg m: Int = 2147483647; \
erg a: Int = if c == 0 { if d != 0 { 10 / d } else { 4 } } \
else { if i < 2 { xs[i] } else { m + 1 } }; show(n: a); \
erg b: Int = if c != 0 { if d != 0 { 10 / d } else { 4 } } \
else { if i > 2 { xs[i] } else { 6 } }; show(n: b); \
erg e: Int = if c == 0 { 1 + if m < 2147483647 { m + 1 } else { 7 } } else { m + 1 }; \
show(n: e);",
        &["4", "6", "8"],
    );
}

/// REQ-CG-0009, REQ-CG-0011, BUG-0145
#[test]
fn a_case_inside_an_if_and_an_if_inside_a_case_arm_run_only_the_taken_branch() {
    assert_main(
        "nested-case-in-if",
        "erg x: Int = if c == 0 { case d { 0 => side(n: 1), _ => side(n: 2), } } \
else { case d { 0 => side(n: 3), _ => side(n: 4), } }; show(n: x);",
        &["1", "1"],
    );
    assert_main(
        "nested-if-in-case",
        "erg y: Int = case c { 0 => if d == 0 { side(n: 5) } else { side(n: 6) }, \
_ => if d == 0 { side(n: 7) } else { side(n: 8) }, }; show(n: y);",
        &["5", "5"],
    );
    assert_main(
        "nested-case-in-case",
        "erg z: Int = case c { 0 => case d { 0 => side(n: 9), _ => side(n: 10), }, \
_ => side(n: 11), }; show(n: z);",
        &["9", "9"],
    );
}

/// REQ-CG-0009, REQ-CG-0011, BUG-0145
#[test]
fn a_conditional_inside_a_statement_of_a_branch_runs_with_that_branch() {
    assert_main(
        "nested-in-statement",
        "erg x: Int = if c == 0 { erg t: Int = if d == 0 { side(n: 1) } else { side(n: 2) }; \
show(n: t + 100); t + 1 } else { erg u: Int = if d == 0 { side(n: 3) } else { side(n: 4) }; u }; \
show(n: x);",
        &["1", "101", "2"],
    );
    assert_main(
        "nested-in-argument-of-statement",
        "erg x: Int = if c == 0 { show(n: if d == 0 { side(n: 1) } else { side(n: 2) }); 5 } \
else { show(n: if d == 0 { side(n: 3) } else { side(n: 4) }); 6 }; show(n: x);",
        &["1", "1", "5"],
    );
}

/// REQ-CG-0009, REQ-CG-0011, BUG-0145
#[test]
fn a_conditional_in_an_else_if_condition_is_evaluated_only_when_the_earlier_ones_fail() {
    assert_main(
        "nested-else-if-evaluated",
        "erg x: Int = if c == 1 { 1 } \
else if (if side(n: 20) == 20 { d == 0 } else { false }) { side(n: 2) } else { 3 }; show(n: x);",
        &["20", "2", "2"],
    );
    assert_main(
        "nested-else-if-skipped",
        "erg x: Int = if c == 0 { 1 } \
else if (if side(n: 30) == 30 { true } else { false }) { side(n: 2) } else { 3 }; show(n: x);",
        &["1"],
    );
}

/// REQ-CG-0010, REQ-CG-0011, BUG-0145
#[test]
fn the_scalars_written_at_both_levels_are_in_the_state_of_the_path_taken() {
    let outer = |k: i32, d: i32| {
        format!(
            "erg k: Int = {k}; erg e: Int = {d}; \
erg x: Int = if k == 1 {{ c = 1; if e == 0 {{ e = 5; c += 10; 1 }} else {{ c = 99; 2 }} }} \
else {{ c = 7; 3 }}; show(n: x); show(n: c); show(n: e);"
        )
    };
    assert_main("nested-writes-first-first", &outer(1, 0), &["1", "11", "5"]);
    assert_main("nested-writes-first-second", &outer(1, 3), &["2", "99", "3"]);
    assert_main("nested-writes-second", &outer(2, 0), &["3", "7", "0"]);
    assert_main(
        "nested-writes-loan-and-case",
        "erg k: Int = 1; erg x: Int = if k == 1 { bump(slot: ins c, n: 5); \
case d { 0 => { bump(slot: ins c, n: 2); c += 1; 4; }, _ => { c = 50; 6; }, } } \
else { c = 70; 8 }; show(n: x); show(n: c);",
        &["4", "8"],
    );
}

/// REQ-CG-0009, REQ-CG-0010, REQ-CG-0011, BUG-0145
#[test]
fn the_nested_conditionals_of_a_statement_are_evaluated_in_source_order() {
    assert_output(
        "nested-order-arguments",
        "verb two(erg a: Int, erg n: Int) { println(int: a + n); } \
verb main() -> Int { erg c: Int = 0; erg d: Int = 0; \
two(a: side(n: 1), n: if c == 0 { if d == 0 { side(n: 2) } else { side(n: 3) } } \
else { side(n: 4) }); return 0; }",
        &["1", "2", "3"],
    );
    assert_main(
        "nested-order-operands",
        "erg x: Int = side(n: 10) + if c == 0 { side(n: 20) + if d == 0 { side(n: 30) } \
else { side(n: 40) } } else { side(n: 50) }; show(n: x);",
        &["10", "20", "30", "60"],
    );
}

/// The nested forms that every position below holds.
const NESTED: [(&str, &str); 6] = [
    ("if-in-if", "if c == 0 { if d == 0 { side(n: 1) } else { side(n: 2) } } else { 3 }"),
    ("case-in-if", "if c == 0 { case d { 0 => side(n: 1), _ => 2, } } else { 3 }"),
    ("if-in-case", "case c { 0 => if d == 0 { side(n: 1) } else { 2 }, _ => 3, }"),
    ("statement", "if c == 0 { erg t: Int = if d == 0 { side(n: 1) } else { 0 }; t } else { 0 }"),
    (
        "else-if",
        "if c == 1 { 0 } else if (if d == 0 { side(n: 1) == 1 } else { false }) { 1 } else { 0 }",
    ),
    ("writes", "if c == 0 { c = 5; if d == 0 { c += 1; side(n: 1) } else { 2 } } else { 3 }"),
];

/// REQ-CG-0009, REQ-CG-0010, REQ-CG-0011, BUG-0145
#[test]
fn a_nested_conditional_in_every_position_does_what_binding_it_first_does() {
    for (nested_label, nested) in NESTED {
        for (position_label, position) in POSITIONS {
            let label = format!("nested-{nested_label}-{position_label}").replace(' ', "-");
            let direct = run_main(&label, &position.replace("{E}", nested));
            let bound = run_main(
                &format!("{label}-bound"),
                &format!("erg w: Int = {nested}; {}", position.replace("{E}", "w")),
            );
            for ((backend, lines, status), (_, expected, _)) in direct.iter().zip(&bound) {
                assert_eq!(lines, expected, "{label} on {backend}");
                assert_eq!(*status, 0, "{label} on {backend}: the program must not trap");
            }
        }
    }
}

/// REQ-CG-0009, REQ-CG-0011, BUG-0145
#[test]
fn a_nested_conditional_is_correct_as_a_returned_value_and_inside_a_returned_branch() {
    assert_output(
        "nested-return",
        "verb pick(erg c: Int, erg d: Int) -> Int { \
return 1 + if c == 0 { if d == 0 { side(n: 1) } else { side(n: 2) } } else { 3 }; } \
verb pick_branch(erg c: Int, erg d: Int) -> Int { \
return if c == 0 { if d == 0 { side(n: 4) } else { side(n: 5) } } else { 6 }; } \
verb main() -> Int { show(n: pick(c: 0, d: 0)); show(n: pick_branch(c: 0, d: 1)); \
return 0; }",
        &["1", "2", "5", "5"],
    );
}

/// REQ-CG-0009, REQ-CG-0011, BUG-0145
#[test]
fn a_nested_conditional_takes_the_integer_type_of_its_position() {
    for (integer, suffix) in [
        ("u8", "u8"),
        ("u16", "u16"),
        ("i32", "i32"),
        ("u32", "u32"),
        ("i64", "i64"),
        ("Usize", ""),
    ] {
        let side = format!("side_t(n: 4{suffix})");
        for (label, conditional, expected) in [
            (
                "tail",
                format!("if c == 0 {{ if c == 1 {{ 3 }} else {{ {side} }} }} else {{ 5 }}"),
                vec!["100", "4", "100", "9", "100", "4", "100", "100", "4"],
            ),
            (
                "literals",
                "if c == 0 { if c == 1 { 3 } else { 7 } } else { 5 }".to_owned(),
                vec!["7", "12", "7", "7"],
            ),
        ] {
            let source = typed_program(integer, suffix, &conditional, false);
            assert_output(&format!("typed-nested-{integer}-{label}"), &source, &expected);
        }
    }
}

/// A conditional value in an argument of the call that a `?` ends, in every
/// place of the `?`: only the branch that is taken acts, and the owner that
/// it hands over is released once on both ways out.
///
/// REQ-CG-0009, REQ-CG-0011
#[test]
fn a_conditional_value_stands_in_the_call_under_a_try() {
    const VERBS: &str = "struct Node { erg id: Int, erg bytes: Buffer, } \
perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } } \
struct Held { erg node: Node, n: Int, } \
verb node(erg id: Int) -> Node { println(int: id + 100); return Node { id: id, bytes: Buffer[2], }; } \
verb keep(dat held: Held) -> Result[Node, Int] { \
if held.n == 7 { return Err(held.n); } return Ok(held.node); } \
verb check(erg n: Int) -> Result[Int, Int] { if n == 7 { return Err(n); } return Ok(n); } \
verb report(dat r: Result[Int, Int]) { \
case dat r { Result.Ok(n) => { println(int: n); }, Result.Err(n) => { println(int: -n); }, }; } ";
    for (label, body, expected) in [
        (
            "binding",
            "erg x = check(n: if c == 1 { side(n: 4) } else { side(n: 7) })?; return Ok(x);",
            ["4", "4", "7", "-7"].as_slice(),
        ),
        (
            "assignment",
            "erg x = 0; x = check(n: case c { 1 => side(n: 4), _ => side(n: 7), })?; return Ok(x);",
            &["4", "4", "7", "-7"],
        ),
        (
            "statement",
            "check(n: if c == 1 { side(n: 4) } else { side(n: 7) })?; return Ok(9);",
            &["4", "9", "7", "-7"],
        ),
        (
            "operand",
            "erg x = 1 + check(n: if c == 1 { side(n: 4) } else { side(n: 7) })? * 2; return Ok(x);",
            &["4", "9", "7", "-7"],
        ),
        (
            "condition",
            "if check(n: case c { 1 => side(n: 4), _ => side(n: 7), })? == 4 { return Ok(5); } return Ok(6);",
            &["4", "5", "7", "-7"],
        ),
        (
            "owner",
            "erg x = keep(held: dat Held { node: if c == 1 { node(id: 1) } else { node(id: 2) }, n: case c { 1 => 4, _ => 7, }, })?; return Ok(x.id);",
            &["101", "1", "1", "102", "2", "-7"],
        ),
    ] {
        let source = format!(
            "{VERBS}verb run(erg c: Int) -> Result[Int, Int] {{ {body} }} \
verb main() -> Int {{ report(r: dat run(c: 1)); report(r: dat run(c: 2)); return 0; }}"
        );
        assert_output(&format!("under-try-{label}"), &source, expected);
    }
}

/// The operands of a literal or a constructor that stands before a conditional
/// value are evaluated before it, and the value is built where it stands.
///
/// REQ-CG-0009, REQ-CG-0011
#[test]
fn the_operands_of_a_literal_before_a_conditional_value_are_evaluated_first() {
    const TYPES: &str = "struct Two { a: Int, b: Int, } struct Deep { two: Two, o: Option[Int], n: Int, } \
verb sum(dat d: Deep) -> Int { return d.two.a * 100 + d.two.b * 10 + d.n; } ";
    for (label, body) in [
        (
            "literal",
            "erg deep = Deep { two: Two { a: side(n: 1), b: side(n: 2), }, o: Option[Int].Some(side(n: 3)), n: if c == 0 { side(n: 4) } else { side(n: 5) }, }; show(n: sum(d: dat deep));",
        ),
        (
            "argument",
            "show(n: sum(d: dat Deep { two: Two { a: side(n: 1), b: side(n: 2), }, o: Option[Int].Some(side(n: 3)), n: case c { 0 => side(n: 4), _ => side(n: 5), }, }));",
        ),
    ] {
        assert_output(
            &format!("literal-order-{label}"),
            &format!("{TYPES}verb main() -> Int {{ {LOCALS}{body} return 0; }}"),
            &["1", "2", "3", "4", "124"],
        );
    }
}
