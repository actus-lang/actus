//! An arm that leaves in the middle of an expression, with `return`, `break`,
//! `continue` or a `?`, releases every value that the statement has made by
//! then (ADR-0125, REQ-CLEAN-0091), by the exit list that analysis planned
//! (REQ-CG-0007). Each program runs on every back end that is built in, under
//! valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Node` prints its number when it ends.
const VERBS: &str = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Pair { erg left: Node, n: Int, erg right: Option[Node], }
struct Holder { plain: Node, n: Int, }
struct View { abs node: Node, n: Int, }
struct Store[T] { erg value: T, n: Int, }
enum E { Both(Node, Int), None, }
perform Drop for Node { verb drop(ins self: Node) { println(int: 0 - self.id); } }
role Keep { verb keep(abs self: Self, dat n: Node, erg k: Int) -> Int; }
perform Keep for Node { verb keep(abs self: Node, dat n: Node, erg k: Int) -> Int { return n.id + k; } }
verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[3], }; }
verb load(erg n: Int) -> Result[Int, Int] { if n > 100 { return Err(n); } return Ok(n); }
verb eat(dat n: Node, erg k: Int) -> Int { return n.id + k; }
verb eat2(dat n: Node, erg k: Int, dat m: Node) -> Int { return n.id + k + m.id; }
verb look(abs n: Node, erg k: Int) -> Int { return n.id + k; }
verb id(erg n: Int) -> Int { return n; }
verb bump(ins x: Int) -> Int { x += 5; return x + 0; }
verb row(erg n: Int) -> Array[Int, 3] { return Array[Int, 3](); }
"#;

/// Runs `body` with the owner `p`, of number 1, and with `c` 1, for which its
/// arm leaves, and then 2.
fn assert_run(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{VERBS}\nverb run(erg c: Int) -> Result[Int, Int] {{ erg p = node(id: 1); {body} return Ok(70); }}\n\
         verb show(erg c: Int) {{ erg r = run(c: c); \
         println(int: case dat r {{ Result.Ok(v) => v, Result.Err(v) => v, }}); }}\n\
         verb main() -> Int {{ show(c: 1); show(c: 2); return 0; }}\n"
    );
    assert_prints(&format!("leaving-{label}"), &source, expected);
}

const EXIT: &str = "if c == 1 { return Ok(60); } else { 4 }";

/// REQ-CLEAN-0091, REQ-CG-0007
#[test]
fn an_arm_that_returns_releases_what_the_statement_made() {
    let exits = |statement: &str| statement.replace("EXIT", EXIT);
    for (label, body, expected) in [
        (
            "literal",
            "erg q = Pair { left: node(id: 2), n: EXIT, right: Option[Node].Some(node(id: 3)), };",
            "-2 -1 60 -3 -2 -1 70",
        ),
        ("moved", "erg q = Pair { left: p, n: EXIT, right: Option[Node].None, };", "-1 60 -1 70"),
        ("plain", "erg q = Holder { plain: p, n: EXIT, };", "-1 60 -1 70"),
        (
            "option",
            "erg q = Pair { left: node(id: 2), n: 1, right: if c == 1 { return Ok(60); } else { Option[Node].Some(node(id: 3)) }, };",
            "-2 -1 60 -3 -2 -1 70",
        ),
        ("payload", "erg e = E.Both(node(id: 2), EXIT);", "-2 -1 60 -2 -1 70"),
        ("generic", "erg s = Store[Node] { value: node(id: 2), n: EXIT, };", "-2 -1 60 -2 -1 70"),
        (
            "nested",
            "erg s = Store[Pair] { value: Pair { left: node(id: 2), n: EXIT, right: Option[Node].None, }, n: 3, };",
            "-2 -1 60 -2 -1 70",
        ),
        ("argument", "println(int: eat(n: dat node(id: 2), k: EXIT));", "-2 -1 60 -2 6 -1 70"),
        (
            "arguments",
            "println(int: eat2(n: dat node(id: 2), k: EXIT, m: dat node(id: 3)));",
            "-2 -1 60 -3 -2 9 -1 70",
        ),
        ("handed", "println(int: eat(n: dat p, k: EXIT));", "-1 60 -1 5 70"),
        ("observed", "println(int: look(n: abs p, k: EXIT));", "-1 60 5 -1 70"),
        ("view", "erg v = View { node: p, n: EXIT, }; println(int: v.n);", "-1 60 4 -1 70"),
        (
            "method",
            "println(int: keep(self: abs p, n: dat node(id: 2), k: EXIT));",
            "-2 -1 60 -2 6 -1 70",
        ),
        (
            "inner",
            "println(int: eat(n: dat node(id: 2), k: id(n: EXIT) + 1));",
            "-2 -1 60 -2 7 -1 70",
        ),
        (
            "literal-argument",
            "println(int: eat(n: dat Node { id: 2, bytes: Buffer[4], }, k: EXIT));",
            "-2 -1 60 -2 6 -1 70",
        ),
        (
            "element",
            "println(int: row(n: 3)[if c == 1 { return Ok(60); } else { 0 }]);",
            "-1 60 0 -1 70",
        ),
        (
            "case",
            "println(int: eat(n: dat node(id: 2), k: case c { 1 => { return Ok(60); }, _ => 4, }));",
            "-2 -1 60 -2 6 -1 70",
        ),
        (
            "two",
            "println(int: eat2(n: dat node(id: 2), k: 4, m: dat Node { id: EXIT, bytes: Buffer[2], }));",
            "-2 -1 60 -4 -2 10 -1 70",
        ),
        (
            "owner-arm",
            "erg q = Pair { left: if c == 1 { node(id: 5) } else { node(id: 6) }, n: EXIT, right: Option[Node].None, };",
            "-5 -1 60 -6 -1 70",
        ),
        (
            "index",
            "erg b = Array[Int, 2](); b[if c == 1 { return Result[Int, Int].Ok(60); } else { 1 }] = 4; println(int: b[1]);",
            "-1 60 4 -1 70",
        ),
        (
            "target",
            "erg b = Array[Int, 8](); b[node(id: 4).id] = eat(n: dat node(id: 2), k: EXIT); println(int: b[4]);",
            "-4 -2 -1 60 -4 -2 6 -1 70",
        ),
        (
            "compound",
            "erg x = 1; x += eat(n: dat node(id: bump(x: ins x)), k: EXIT); println(int: x);",
            "-6 -1 60 -6 11 -1 70",
        ),
        (
            "under-a-try",
            "erg x = 1; x += load(n: eat(n: dat node(id: 2), k: EXIT))?; println(int: x);",
            "-2 -1 60 -2 7 -1 70",
        ),
        (
            "else-if",
            "if c == 5 { println(int: 5); } else if eat(n: dat node(id: 2), k: EXIT) == 6 { println(int: 6); }",
            "-2 -1 60 -2 6 -1 70",
        ),
    ] {
        assert_run(label, &exits(body), expected);
    }
}

/// REQ-CLEAN-0091, REQ-CG-0007
#[test]
fn an_arm_that_leaves_a_loop_releases_what_the_statement_made() {
    for (label, body, expected) in [
        (
            "break",
            "for erg i: Int in 0..3 { println(int: eat(n: dat node(id: i + 2), k: if i == c { break; } else { 4 })); }",
            "-2 6 -3 -1 70 -2 6 -3 7 -4 -1 70",
        ),
        (
            "continue",
            "for erg i: Int in 0..3 { erg q = Pair { left: node(id: i + 2), n: if i == c { continue; } else { 4 }, \
right: Option[Node].None, }; println(int: q.n); }",
            "4 -2 -3 4 -4 -1 70 4 -2 4 -3 -4 -1 70",
        ),
    ] {
        assert_run(label, body, expected);
    }
}

/// REQ-CLEAN-0091, REQ-CLEAN-0047, REQ-CLEAN-0048
#[test]
fn a_try_in_an_arm_releases_what_the_statement_made() {
    for (label, body, expected) in [
        (
            "literal",
            "erg q = Pair { left: node(id: 2), n: if c == 1 { load(n: 160)? } else { 4 }, right: Option[Node].None, };",
            "-2 -1 160 -2 -1 70",
        ),
        (
            "argument",
            "println(int: eat(n: dat node(id: 2), k: if c == 1 { load(n: 160)? } else { 4 }));",
            "-2 -1 160 -2 6 -1 70",
        ),
        (
            "statement",
            "println(int: eat(n: dat node(id: 2), k: if c == 1 { erg v = load(n: 160)?; v } else { 4 }));",
            "-2 -1 160 -2 6 -1 70",
        ),
        (
            "case",
            "println(int: id(n: case c { 2 => load(n: 6)?, _ => load(n: 160)?, }));",
            "-1 160 6 -1 70",
        ),
    ] {
        assert_run(&format!("try-{label}"), body, expected);
    }
}

/// REQ-CG-0011
#[test]
fn nothing_runs_after_an_arm_that_has_left() {
    for (label, body, expected) in [
        (
            "statement",
            "erg x = if c == 1 { return Ok(60); println(int: 9); 3 } else { 4 }; println(int: x);",
            "-1 60 4 -1 70",
        ),
        (
            "case-statement",
            "erg x = case c { 1 => { return Ok(60); println(int: 9); 3; }, _ => 4, }; println(int: x);",
            "-1 60 4 -1 70",
        ),
        (
            "every-arm",
            "erg x = if c == 1 { return Ok(60); 3 } else { return Err(61); }; println(int: x);",
            "-1 60 -1 61",
        ),
        (
            "every-case-arm",
            "erg x = case c { 1 => { return Ok(60); 3; }, _ => { return Err(61); }, }; println(int: x);",
            "-1 60 -1 61",
        ),
        (
            "inner",
            "erg x = if c == 1 { erg y = if c == 1 { return Ok(60); 3 } else { return Err(61); }; y } else { 4 }; println(int: x);",
            "-1 60 4 -1 70",
        ),
        (
            "inner-case",
            "erg x = case c { 1 => { erg y = case c { 1 => { return Ok(60); 3; }, _ => { return Err(61); }, }; y; }, _ => 4, }; println(int: x);",
            "-1 60 4 -1 70",
        ),
    ] {
        assert_run(&format!("after-{label}"), body, expected);
    }
}

/// A conditional value whose every arm leaves hands its place nothing, whatever the place is.
///
/// REQ-CLEAN-0091
#[test]
fn a_conditional_whose_every_arm_leaves_hands_nothing_over() {
    let exits = "if c == 1 { return Ok(60); } else { return Ok(61); }";
    for (label, body) in [
        ("binding", format!("erg x = {exits};")),
        ("typed", format!("erg x: Int = {exits}; println(int: x);")),
        ("case", "erg x = case c { 1 => { return Ok(60); }, _ => { return Ok(61); }, };".to_owned()),
        ("assigned", format!("erg x = 3; x = {exits}; println(int: x);")),
        ("loop", "erg x = 3; loop { x = if c == 1 { return Ok(60); } else { break; }; } return Ok(x + 58);".to_owned()),
    ] {
        assert_run(&format!("every-{label}"), &body, "-1 60 -1 61");
    }
}

/// A `?` stands in any statement of an arm, and the owners of the arm and of the verb are released
/// when it leaves.
///
/// REQ-TYPE-0010, REQ-CLEAN-0048
#[test]
fn a_try_in_a_statement_of_an_arm_leaves_the_verb() {
    for (label, body, expected) in [
        (
            "if",
            "erg x = if c < 9 { erg q = node(id: 2); if c == 1 { load(n: 101)?; } else { println(int: 5); } q.id } else { 0 }; println(int: x);",
            "-2 -1 101 5 -2 2 -1 70",
        ),
        (
            "loop",
            "erg x = case c { 9 => 0, _ => { erg n = 0; for erg i in 0..3 { erg q = node(id: 4 + i); n += load(n: 100 + i - c)?; } n; }, }; println(int: x);",
            "-4 -5 -6 -1 101 -4 -5 -6 297 -1 70",
        ),
        (
            "operand",
            "if c < 9 && (c == 2 || load(n: 100 + c)? > 3) { println(int: 6); }",
            "-1 101 6 -1 70",
        ),
        (
            "buffer",
            "erg b = Buffer[load(n: 102 - c)?]; println(int: buffer_length(buffer: abs b));",
            "-1 101 100 -1 70",
        ),
    ] {
        assert_run(&format!("arm-try-{label}"), body, expected);
    }
}

/// A returned `case` with an arm that ends with a `loop` or a block: the value of every other arm
/// was lost, and the program stopped where the verb had returned.
const JOINED: &str = r#"
verb number(erg c: Int) -> Int {
    return case c {
        0 => { loop { return 7; } },
        1 => { { return 5; } },
        2 => if c == 1 { 8 } else { 9 },
        3 => { erg n = node(id: 30); look(n: abs n, k: 1); },
        5 => { loop { } },
        _ => 2,
    };
}
verb whole(erg c: Int, dat p: Node) -> Node {
    return case c {
        0 => { loop { return p; } },
        1 => { erg made = node(id: 11); made; },
        2 => case c { 2 => { erg inner = node(id: 12); loop { return inner; } }, _ => node(id: 13), },
        _ => { erg other = node(id: 14); node(id: 15 + look(n: abs other, k: 0)); },
    };
}
verb main() -> Int {
    println(int: number(c: 0) * 1000 + number(c: 1) * 100 + number(c: 2) * 10 + number(c: 4));
    println(int: number(c: 3));
    for erg i in 0 .. 4 {
        erg p = node(id: 1);
        erg q = whole(c: i, p: dat p);
        println(int: q.id);
    }
    return 0;
}
"#;

/// REQ-CG-0063, REQ-CLEAN-0022
#[test]
fn an_arm_that_ends_with_a_loop_leaves_the_values_of_the_other_arms() {
    let expected = "7592 -30 31 1 -1 -1 11 -11 -1 12 -12 -14 -1 29 -29";
    assert_prints("joined-returns", &format!("{VERBS}{JOINED}"), expected);
}

/// A `return` in an arm of a returned conditional says nothing about the conditional that ends
/// the arm: each of its arms still leaves the verb by the exit list of its own. The
/// owner was released twice where the arm had released it, and never where another arm had.
///
/// GitHub issue #299.
/// REQ-CLEAN-0022, REQ-CLEAN-0025, REQ-CLEAN-0002
#[test]
fn a_return_before_the_conditional_that_ends_a_returned_arm_leaves_its_exits() {
    let tail = "if k == 5 { 3; } else { 4; }";
    let early = "if k == 1 { return 8; }";
    for (label, value, expected) in [
        ("released", format!("case k {{ 0 => {{ {early} drop(d); {tail} }}, _ => 5, }}"), "-2 4"),
        (
            "released-elsewhere",
            format!("case k {{ 0 => {{ {early} {tail} }}, _ => {{ drop(d); 5; }}, }}"),
            "-2 4",
        ),
        ("if", format!("if k < 9 {{ {early} drop(d); {tail} }} else {{ 5 }}"), "-2 4"),
        (
            "case-in-a-loop",
            format!(
                "case k {{ 0 => {{ loop {{ {early} break; }} drop(d); case k {{ 5 => 3, _ => 4, }}; }}, _ => 5, }}"
            ),
            "-2 4",
        ),
        (
            "early-conditional",
            format!(
                "case k {{ 0 => {{ if k == 1 {{ return if k == 2 {{ 6 }} else {{ 7 }}; }} drop(d); {tail} }}, _ => 5, }}"
            ),
            "-2 4",
        ),
    ] {
        let source = format!(
            "{VERBS}\nverb run(erg k: Int, dat d: Node) -> Int {{ return {value}; }}\n\
             verb main() -> Int {{ erg d = node(id: 2); println(int: run(k: 0, d: dat d)); return 0; }}\n"
        );
        assert_prints(&format!("early-return-{label}"), &source, expected);
    }
}

/// An arm of a `case` that is one expression is an arm like a block: what a literal, a
/// constructor or a call in it has made by then is released when a later part of it leaves
///. It was never released.
///
/// GitHub issue #300.
/// REQ-CLEAN-0091, REQ-CLEAN-0048
#[test]
fn a_bare_arm_releases_what_it_made_when_a_part_of_it_leaves() {
    let some = "Option[Node].Some(node(id: 5))";
    for (label, value) in [
        ("literal", format!("erg q = case c {{ 3 => Pair {{ left: node(id: 4), n: 0, right: {some}, }}, _ => Pair {{ left: node(id: 2), n: EXIT, right: Option[Node].None, }}, }};")),
        ("constructor", "erg q = case c { 3 => E.None, _ => E.Both(node(id: 2), EXIT), };".to_owned()),
        ("call", "erg q = case c { 3 => 1, _ => eat(n: dat node(id: 2), k: EXIT), };".to_owned()),
        ("statement", "case c { 3 => 1, _ => eat(n: dat node(id: 2), k: EXIT), };".to_owned()),
        ("case-operand", "erg q = case c { 3 => 1, _ => eat(n: dat node(id: 2), k: case c { 1 => { return Ok(60); }, _ => 4, }), };".to_owned()),
    ] {
        assert_run(&format!("bare-{label}"), &value.replace("EXIT", EXIT), "-2 -1 60 -2 -1 70");
    }
}

/// GitHub issues #339 and #341: a condition and an operand of `!`, `-`, `-%` and `~` whose every
/// arm leaves hand nothing over, so there is no value whose type could be wrong, whatever the
/// place around them expects.
///
/// REQ-TYPE-0077
#[test]
fn a_condition_and_an_operand_that_leave_have_no_type() {
    let leaves = "(if c == 1 { return Ok(60); } else { return Ok(61); })";
    let matched = "(case c { 1 => { return Ok(60); }, _ => { return Ok(61); }, })";
    for (label, body) in [
        ("typed", format!("erg r: Int = if {leaves} {{ 4 }} else {{ 5 }};")),
        ("untyped", format!("erg r = if {matched} {{ 4 }} else {{ 5 }};")),
        ("assigned", format!("erg r = 1; r = if {leaves} {{ 4 }} else {{ 5 }};")),
        (
            "else-if",
            format!("erg r: Int = if c == 9 {{ 4 }} else if {leaves} {{ 6 }} else {{ 5 }};"),
        ),
        ("statement", format!("if {leaves} {{ drop(p); return Ok(62); }}")),
        ("not", format!("erg r = !{leaves};")),
        ("negated", format!("erg r = -{matched};")),
        ("wrapped", format!("erg r = -%{leaves};")),
        ("complement", format!("erg r = ~{leaves};")),
        ("condition", format!("if !{leaves} {{ return Ok(62); }}")),
    ] {
        assert_run(&format!("typeless-{label}"), &body, "-1 60 -1 61");
    }
}

/// An operand of an operator of two whose every arm leaves hands nothing over. What stands before
/// it is evaluated and released once, and what stands after it is not evaluated.
/// GitHub issue #379
/// REQ-TYPE-0077, REQ-CLEAN-0047
#[test]
fn an_operator_beside_an_operand_that_leaves_computes_nothing() {
    let leaves = "(if c == 1 { return Ok(60); } else { return Ok(61); })";
    let matched = "(case c { 1 => { return Ok(60); }, _ => { return Ok(61); }, })";
    let made = "eat(n: dat node(id: 3), k: 4)";
    for (label, operators, given, name) in [
        ("number", "+ - * / % +% +| & | ^ == != < <= > >=", "", "k"),
        ("shift", "<< >>", " as u8", "7u8"),
        ("truth", "&& == !=", " == 7", "(k == 4)"),
    ] {
        let number = format!("({made}{given})");
        for (position, operator) in operators.split(' ').enumerate() {
            let run = |side: &str, value: String, printed: &str| {
                let label = format!("binary-{label}-{position}-{side}");
                let body = format!("erg k = 4; erg r = {value};");
                assert_run(&label, &body, printed);
            };
            run("left", format!("{leaves} {operator} {number}"), "-1 60 -1 61");
            run("both", format!("{matched} {operator} {leaves}"), "-1 60 -1 61");
            run("right", format!("{number} {operator} {matched}"), "-3 -1 60 -3 -1 61");
            run("name", format!("{matched} {operator} {name}"), "-1 60 -1 61");
        }
    }
}
