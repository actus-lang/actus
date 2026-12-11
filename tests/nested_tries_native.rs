//! A `?` inside an operand that is evaluated before another operand with a `?`
//! is a step of its own, like the last one (ADR-0125).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Node` prints its number when it ends; a verb fails for the number `bad`.
const TYPES: &str = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Pair { erg left: Node, erg right: Node, }
struct Both { erg pair: Pair, erg last: Node, n: Int, }

perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } }

verb node(erg id: Int, erg bad: Int) -> Result[Node, Int] {
    if id == bad { return Err(id); }
    return Ok(Node { id: id, bytes: Buffer[3], });
}
verb number(erg value: Int, erg bad: Int) -> Result[Int, Int] {
    println(int: value + 1000);
    if value == bad { return Err(value); }
    return Ok(value);
}
"#;

/// Prints the value or, plus 90000, the failure of a run without a failing
/// number and of a run where 2 fails.
fn assert_runs(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{TYPES}\nverb run(erg bad: Int) -> Result[Int, Int] {{\n{body}\n}}\n\
         verb show(erg bad: Int) {{\n    erg result = run(bad: bad);\n    \
         println(int: case dat result {{ Result.Ok(n) => n, Result.Err(n) => n + 90000, }});\n}}\n\
         verb main() -> Int {{ show(bad: 99); show(bad: 2); return 0; }}\n"
    );
    assert_prints(label, &source, expected);
}

/// REQ-CLEAN-0042, REQ-CLEAN-0044
#[test]
fn both_operands_of_an_operator_hold_a_try() {
    assert_runs(
        "operator",
        "    erg total = (number(value: 2, bad: bad)? + 1) * number(value: 5, bad: bad)?;
    return Ok(total + (number(value: 1, bad: bad)? * (number(value: 3, bad: bad)? + 7)));",
        "1002 1005 1001 1003 25 1002 90002",
    );
}

/// REQ-CLEAN-0042, REQ-CLEAN-0044
#[test]
fn a_struct_literal_inside_a_literal_holds_a_try_before_another() {
    assert_runs(
        "literal",
        "    erg both = Both {
        pair: Pair { left: node(id: 1, bad: bad)?, right: node(id: 3, bad: bad)?, },
        last: node(id: 2, bad: bad)?,
        n: number(value: 4, bad: bad)?,
    };
    return Ok(both.pair.left.id * 10 + both.pair.right.id);",
        "1004 2 3 1 13 3 1 90002",
    );
}
