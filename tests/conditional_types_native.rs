//! The type of a conditional is that of the arms that stay (REQ-OWN-0097, REQ-TYPE-0019), at every
//! depth and through every `else if`, and a conditional that nothing receives is the statement it
//! is (REQ-CG-0065, REQ-CLEAN-0098). Each program runs on every back end that is built in, under
//! valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Node` prints its number when it ends.
const VERBS: &str = r#"
struct Node { erg bytes: Buffer, id: Int, }
struct Twin { erg bytes: Buffer, id: Int, more: Int, }
struct Holder { erg node: Node, n: Int, }
perform Drop for Node { verb drop(ins self: Node) { println(int: 0 - self.id); } }
verb node(erg id: Int) -> Node { return Node { bytes: Buffer[3], id: id, }; }
verb load(erg id: Int) -> Result[Node, Int] { if id > 90 { return Err(id); } return Ok(node(id: id)); }
verb seven() -> Int { println(int: 7); return 7; }
verb yes(erg n: Int) -> Bool { println(int: n); return true; }
verb no(erg n: Int) -> Bool { println(int: n); return false; }
verb sees(abs a: Node) -> Bool { println(int: a.id); return a.id > 1; }
verb takes(dat a: Node) -> Bool { println(int: a.id); return a.id > 1; }
verb tries(erg n: Int) -> Result[Bool, Int] { println(int: n); if n > 90 { return Err(n); } return Ok(n > 1); }
verb weighs(abs a: Node) -> Result[Bool, Int] { return tries(n: a.id); }
"#;

/// Runs `body` in a verb that returns an `Int` for `k` 0, 1 and 2, and prints what it returns.
fn assert_run(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{VERBS}\nverb run(erg k: Int) -> Result[Int, Int] {{ {body} }}\n\
         verb show(erg k: Int) {{ erg r = run(k: k); \
         println(int: case dat r {{ Result.Ok(v) => v, Result.Err(v) => v, }}); }}\n\
         verb main() -> Int {{ show(k: 0); show(k: 1); show(k: 2); return 0; }}\n"
    );
    assert_prints(&format!("conditional-types-{label}"), &source, expected);
}

/// An arm that has left hands nothing over, whatever is written after it: the `if` was typed by
/// the first arm, and the release of a `Node` ran on a `Twin`.
/// REQ-OWN-0097, REQ-CG-0051
#[test]
fn an_unreached_value_gives_an_if_no_type() {
    let twin = "Twin { bytes: Buffer[2], id: 5, more: 6, }";
    for (label, body, expected) in [
        (
            "struct",
            &*format!(
                "erg v = if k == 0 {{ return Ok(9); node(id: 1) }} else {{ {twin} }}; return Ok(v.id + v.more);"
            ),
            "9 11 11",
        ),
        (
            "owner",
            "erg v = if k == 0 { return Ok(9); 8 } else { node(id: 4) }; return Ok(v.id);",
            "9 -4 4 -4 4",
        ),
        (
            "width",
            "erg w = 6u16; erg v = if k == 0 { return Ok(9); 8 } else { w }; return Ok(v as Int);",
            "9 6 6",
        ),
        (
            "call",
            "erg v = if k == 0 { return Ok(9); println(int: 1); } else { 5 }; return Ok(v);",
            "9 5 5",
        ),
        (
            "chain",
            "erg w = 6u16; erg v = if k == 0 { return Ok(9); \"x\" } else if k == 1 { return Ok(8); 7 } \
             else { w }; return Ok(v as Int);",
            "9 8 6",
        ),
    ] {
        assert_run(label, body, expected);
    }
}

/// REQ-TYPE-0019, REQ-OWN-0111, REQ-CG-0054
#[test]
fn an_else_if_is_a_value_at_every_depth() {
    for (label, body, expected) in [
        (
            "nested",
            "erg v = if k < 2 { if k == 0 { node(id: 1) } else if k == 1 { node(id: 2) } else { node(id: 3) } } \
             else { node(id: 4) }; return Ok(v.id);",
            "-1 1 -2 2 -4 4",
        ),
        (
            "field",
            "erg h = Holder { node: if k == 0 { node(id: 1) } else if k == 1 { load(id: 99)? } \
             else { node(id: 3) }, n: 1, }; return Ok(h.node.id);",
            "-1 1 99 -3 3",
        ),
        (
            "arrays",
            "erg v = case k { 0 => { if k == 1 { Array[Int, 2](); } else if k == 2 { Array[Int, 2](); } \
             else { Array[Int, 2](); } }, _ => Array[Int, 2](), }; v[1] = k; return Ok(v[1]);",
            "0 1 2",
        ),
        (
            "view",
            "abs v: u8 = ref (if k == 0 { 3 } else { 4 }); abs f: f32 = ref (if k == 0 { 3.0 } else { 4.0 }); \
             return Ok(v as Int);",
            "3 4 4",
        ),
    ] {
        assert_run(label, body, expected);
    }
}

/// REQ-CG-0065, REQ-CLEAN-0098
#[test]
fn a_conditional_that_nothing_receives_is_built_and_releases_the_values_of_its_arms() {
    for (label, arm, expected) in [
        ("scalar", "if k == 0 { 1 } else { seven() }", "50 50 7 50"),
        ("made", "if k == 0 { node(id: 1) } else { node(id: 2) }", "-1 50 -8 50 -2 50"),
        ("local", "if k == 0 { erg n = node(id: 1); n } else { node(id: 2) }", "-1 50 -8 50 -2 50"),
        ("payload", "if k == 0 { load(id: 1)? } else { load(id: 99)? }", "-1 50 -8 50 99"),
        (
            "nested",
            "if k == 0 { if k == 0 { node(id: 1) } else { node(id: 2) } } else if k == 2 { node(id: 3) } \
             else { node(id: 4) }",
            "-1 50 -8 50 -3 50",
        ),
        (
            "case",
            "if k == 0 { case k { 0 => node(id: 1), _ => node(id: 2), } } else { node(id: 3) }",
            "-1 50 -8 50 -3 50",
        ),
    ] {
        let other = if label == "scalar" { "0" } else { "node(id: 8)" };
        let body = format!("case k {{ 1 => {other}, _ => {arm}, }}; return Ok(50);");
        assert_run(&format!("discarded-{label}"), &body, expected);
    }
}

/// An `&&` or an `||` written as a statement is the `if` that runs its right operand only when the
/// left one does not decide. It passed the check and was not built (GitHub issue #237).
/// REQ-CG-0065, REQ-CG-0009
#[test]
fn an_operator_that_nothing_receives_runs_its_right_operand_only_when_it_is_reached() {
    for (label, statements, expected) in [
        ("and", "k > 0 && yes(n: 5);", "50 5 50 5 50"),
        ("or", "k > 0 || yes(n: 5);", "5 50 50 50"),
        ("group", "(no(n: k) || yes(n: 5));", "0 5 50 1 5 50 2 5 50"),
        ("calls", "yes(n: 1) || yes(n: 2); no(n: 3) && yes(n: 4);", "1 3 50 1 3 50 1 3 50"),
        ("chain", "k > 0 && k > 1 && yes(n: 5);", "50 50 5 50"),
        ("inner", "k > 1 || (k > 0 && yes(n: 5));", "50 5 50 50"),
        (
            "both",
            "(k > 1 || yes(n: 4)) && (k == 0 || no(n: 5)) || yes(n: 6);",
            "4 50 4 5 6 50 5 6 50",
        ),
        ("if", "k > 0 && (if k == 1 { yes(n: 2) } else { no(n: 4) });", "50 2 50 4 50"),
    ] {
        assert_run(&format!("operator-{label}"), &format!("{statements} return Ok(50);"), expected);
    }
}

/// What the right operand makes is released there, when it is reached and on the path of its `?`
/// too (GitHub issue #237).
/// REQ-CG-0065, REQ-CG-0009, REQ-CLEAN-0098
#[test]
fn an_operator_that_nothing_receives_releases_what_its_operands_make() {
    for (label, statements, expected) in [
        ("lent", "k > 0 && sees(a: abs node(id: k));", "50 1 -1 50 2 -2 50"),
        ("handed-over", "k > 0 && takes(a: dat node(id: k));", "50 1 -1 50 2 -2 50"),
        (
            "both",
            "sees(a: abs node(id: k)) && sees(a: abs node(id: 7));",
            "0 0 50 1 -1 50 2 -2 7 -7 50",
        ),
        (
            "inner",
            "k > 0 || (sees(a: abs node(id: 3)) && sees(a: abs node(id: 4)));",
            "3 -3 4 -4 50 50 50",
        ),
        ("left-try", "tries(n: k * 50)? && sees(a: abs node(id: 3));", "0 50 50 3 -3 50 100 100"),
        ("right-try", "k > 0 && weighs(a: abs node(id: k * 50))?;", "50 50 -50 50 100 -100 100"),
        (
            "inner-try",
            "erg p = node(id: 6); k > 0 && (k > 1 || weighs(a: abs node(id: 95))?);",
            "-6 50 95 -95 -6 95 -6 50",
        ),
    ] {
        assert_run(&format!("operands-{label}"), &format!("{statements} return Ok(50);"), expected);
    }
}

/// It is the same statement in a loop, in an arm and at the end of a block (GitHub issue #237).
/// REQ-CG-0065, REQ-CG-0009
#[test]
fn an_operator_that_nothing_receives_is_a_statement_in_every_block() {
    for (label, statements, expected) in [
        (
            "loop",
            "for erg i in 0 .. 3 { i == k && sees(a: abs node(id: i)); if i == 1 { break; } }",
            "0 0 50 1 -1 50 50",
        ),
        (
            "case-arm",
            "case k { 1 => k > 5 || sees(a: abs node(id: 2)), _ => k > 1 && yes(n: 4), };",
            "50 2 -2 50 4 50",
        ),
        (
            "case-block",
            "case k { 1 => { seven(); no(n: 1) || yes(n: 2); }, _ => { k > 1 && yes(n: 4); }, };",
            "50 7 1 2 50 4 50",
        ),
        (
            "if-arm",
            "if k == 1 { no(n: 1) || yes(n: 2); } else if k == 2 { yes(n: 3) && yes(n: 4); } \
             else { k > 1 || yes(n: 5); }",
            "5 50 1 2 50 3 4 50",
        ),
        (
            "value-arm",
            "erg v = if k == 1 { no(n: 1) && yes(n: 9); 3 } else { k > 1 || yes(n: 4); 5 }; println(int: v);",
            "4 5 50 1 3 50 5 50",
        ),
    ] {
        assert_run(
            &format!("operator-in-{label}"),
            &format!("{statements} return Ok(50);"),
            expected,
        );
    }
    let source = format!(
        "{VERBS}\nverb act(erg k: Int) {{ seven(); k > 0 && yes(n: 5); }}\n\
         verb main() -> Int {{ act(k: 0); act(k: 1); return 0; }}\n"
    );
    assert_prints("operator-ends-a-verb", &source, "7 7 5");
}

/// An owner that the arm names has left its binding for a value that nobody receives. The arms
/// that do not name it release it, so it ends once on every path.
/// REQ-CLEAN-0098, REQ-OWN-0111
#[test]
fn an_owner_that_a_discarded_conditional_names_is_released_once() {
    let body = "erg p = node(id: 6); case k { 0 => if k == 0 { p } else { node(id: 1) }, \
                1 => { erg q = p; seven(); }, _ => if k == 1 { node(id: 2) } else { node(id: 3) }, }; \
                return Ok(50);";
    assert_run("named", body, "-6 50 7 -6 50 -3 -6 50");
}

/// The condition of an `else if` of a returned `if` ran the right operand of an `&&` or an `||`
/// always, and was not built when it held a conditional.
/// REQ-CG-0009, REQ-CG-0011, REQ-CG-0040
#[test]
fn the_condition_of_an_else_if_that_is_returned_is_a_condition_like_the_first() {
    let table = "erg cells = Array[Int, 2](); cells[0] = 4; cells[1] = 5; ";
    for (label, body, expected) in [
        (
            "and",
            "return if k == 0 { 1 } else if k == 1 && seven() == 7 { 2 } else { 3 };",
            "1 7 2 3",
        ),
        (
            "or",
            "return if k == 0 { 1 } else if k == 1 || seven() == 8 { 2 } else { 3 };",
            "1 2 7 3",
        ),
        (
            "index",
            "return if k == 0 { 1 } else if k < 2 && cells[k] == 5 { 2 } else { 3 };",
            "1 2 3",
        ),
        (
            "case",
            "return if k == 0 { 1 } else if (case k { 1 => true, _ => seven() == 8, }) { 2 } else { 3 };",
            "1 2 7 3",
        ),
        (
            "arm",
            "return case k { 0 => { if k == 1 { 1; } else if k == 2 && seven() == 7 { 2; } else { 3; } }, \
             _ => if k == 0 { 4 } else if (if k == 1 { seven() == 7 } else { false }) { 5 } else { 6 }, };",
            "3 7 5 6",
        ),
    ] {
        let source = format!(
            "{VERBS}\nverb pick(erg k: Int) -> Int {{ {table}{body} }}\n\
             verb main() -> Int {{ for erg k in 0 .. 3 {{ println(int: pick(k: k)); }} return 0; }}\n"
        );
        assert_prints(&format!("else-if-{label}"), &source, expected);
    }
}
