//! An owner that an arm of an `if` or a `case` value gives a new value is
//! what that arm left it as after the conditional (ADR-0133).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Node` prints its number when it ends.
const TYPES: &str = r#"
enum Step { First, Second, Third, }
struct Node { erg id: Int, erg bytes: Buffer, }
struct Large { pad: Array[u8, 70000], erg node: Node, }

perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } }

verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[3], }; }
verb large(erg id: Int) -> Large {
    return Large { pad: Array[u8, 70000](), node: node(id: id), };
}
verb attempt(erg id: Int) -> Result[Node, Int] {
    if id == 0 { return Err(0); }
    return Ok(node(id: id));
}
verb take(dat node: Node) -> Int { return node.id; }
"#;

/// Runs `body`, the statements of a verb that takes `n`, with `n` from 0 to 2.
fn assert_runs(label: &str, verbs: &str, body: &str, expected: &str) {
    let source = format!(
        "{TYPES}{verbs}\nverb run(erg n: Int) -> Result[Int, Int] {{\n{body}\n}}\n\
         verb main() -> Int {{\n    for erg n: Int in 0..3 {{\n        \
         erg result = run(n: n);\n        \
         println(int: case dat result {{ Result.Ok(v) => v, Result.Err(v) => v + 90000, }});\n    \
         }}\n    return 0;\n}}\n"
    );
    assert_prints(label, &source, expected);
}

/// BUG-0276, REQ-CG-0010
#[test]
fn an_arm_replaces_a_struct() {
    assert_runs(
        "struct",
        "",
        "    erg held = node(id: 100);
    erg v = if n == 1 { held = node(id: 1); 5 } else { 6 };
    println(int: held.id + v + 1000);
    v = if n == 2 { held = attempt(id: 2)?; held = node(id: 3); 7 } else { 8 };
    return Ok(held.id * 10 + v);",
        "1106 100 1008 100 1006 1 18 1106 100 2 3 37",
    );
}

/// BUG-0276, REQ-CG-0010
#[test]
fn an_arm_replaces_a_buffer() {
    assert_runs(
        "buffer",
        "",
        "    erg held = Buffer[2];
    erg v = if n == 1 { held = Buffer[5]; held[4] = 9; 5 } else { held[1] = 8; 2 };
    return Ok(held[if n == 1 { 4 } else { 1 }] as Int * 10 + v);",
        "82 95 82",
    );
}

/// BUG-0276, REQ-CG-0010
#[test]
fn an_arm_replaces_an_enum() {
    assert_runs(
        "enum",
        "",
        "    erg held = Option[Node].Some(node(id: 100));
    erg v = if n == 1 { held = Option[Node].None; 5 } else { 6 };
    return Ok(case abs held { Option.Some(node) => node.id, Option.None => v, });",
        "100 100 100 5 100 100",
    );
}

/// BUG-0276, REQ-CG-0010, REQ-CG-0026
#[test]
fn an_arm_replaces_a_large_struct() {
    assert_runs(
        "large",
        "",
        "    erg held = large(id: 100);
    erg v = if n == 1 { held = large(id: 1); 5 } else { 6 };
    return Ok(held.node.id + v + 1000);",
        "100 1106 100 1 1006 100 1106",
    );
}

/// BUG-0276, REQ-CG-0010
#[test]
fn an_arm_of_a_chain_in_a_loop_replaces_an_owner() {
    assert_runs(
        "chain",
        "",
        "    erg held = node(id: 100);
    erg other = node(id: 200);
    erg i = 0;
    loop {
        if i == n { break; }
        erg v = if i == 1 {
            erg t = take(node: dat held);
            held = node(id: 1);
            t
        } else {
            erg w = if i == 0 { other = node(id: 201); held = node(id: 50); 3 } else { 4 };
            w + 1
        };
        println(int: held.id + v + 1000);
        i += 1;
    }
    return Ok(held.id + other.id);",
        "200 100 300 200 100 1054 201 50 251 200 100 1054 50 1051 201 1 202",
    );
}

/// BUG-0276, REQ-CG-0010
#[test]
fn a_returned_conditional_replaces_a_loan_and_an_owner() {
    assert_runs(
        "return",
        "verb set(ins at: Node, erg n: Int) -> Int {
    erg held = node(id: 60);
    return if n == 1 { at = node(id: 9); held = node(id: 61); 4 } else { 5 };
}",
        "    erg held = node(id: 100);
    erg v = set(at: ins held, n: n);
    return Ok(held.id + v + 1000);",
        "60 100 1105 100 60 61 9 1013 60 100 1105",
    );
}

/// BUG-0276, REQ-CG-0010
#[test]
fn an_arm_of_a_case_value_replaces_an_owner() {
    assert_runs(
        "case",
        "",
        "    erg held = node(id: 100);
    erg at = if n == 0 { Step.First } else if n == 1 { Step.Second } else { Step.Third };
    erg v = case at {
        Step.First => 4,
        Step.Second => { held = node(id: 3); 7; },
        Step.Third => { held = node(id: 4); held = node(id: 5); 8; },
    };
    return Ok(held.id + v + 1000);",
        "100 1104 100 3 1010 100 4 5 1013",
    );
}
