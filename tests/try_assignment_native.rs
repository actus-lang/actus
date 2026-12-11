//! A place that takes the payload of a `?` (`k = load()?;`, `s.k = load()?;`)
//! holds the new value on every path and in every iteration that follows
//! (ADR-0125), and the `Err` path releases what the place held before.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Node` prints its number when it ends; `make` fails for the number `bad`.
const TYPES: &str = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Pair { erg node: Node, n: Int, }
struct Large { pad: Array[u8, 70000], erg node: Node, }

perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } }

verb make(erg id: Int, erg bad: Int) -> Result[Node, Int] {
    if id == bad { return Err(id); }
    return Ok(Node { id: id, bytes: Buffer[3], });
}
verb buffer(erg id: Int, erg bad: Int) -> Result[Buffer, Int] {
    if id == bad { return Err(id); }
    erg bytes = Buffer[8];
    bytes[0] = id as u8;
    return Ok(bytes);
}
verb large(erg id: Int, erg bad: Int) -> Result[Large, Int] {
    return Ok(Large { pad: Array[u8, 70000](), node: make(id: id, bad: bad)?, });
}
verb number(erg value: Int, erg bad: Int) -> Result[Int, Int] {
    if value == bad { return Err(value); }
    return Ok(value);
}
verb end(dat node: Node) { println(int: node.id + 7000); }
verb show(dat result: Result[Int, Int]) -> Int {
    return case dat result { Result.Ok(n) => n, Result.Err(n) => n + 90000, };
}
"#;

/// Runs `body`, the statements of a verb that takes `bad`, the number `make`
/// fails for: once with a number it never reaches, and once with 2. It prints
/// `expected`; 90002 is the failure.
fn assert_runs(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{TYPES}\nverb run(erg bad: Int) -> Result[Int, Int] {{\n{body}\n}}\n\
         verb main() -> Int {{\n    println(int: show(result: dat run(bad: 99)));\n    \
         println(int: show(result: dat run(bad: 2)));\n    return 0;\n}}\n"
    );
    assert_prints(label, &source, expected);
}

/// BUG-0272, REQ-CLEAN-0088, REQ-CG-0023
#[test]
fn an_owner_dropped_in_a_for_loop_takes_a_new_value() {
    assert_runs(
        "for",
        "    erg k = make(id: 100, bad: bad)?;
    for erg i: Int in 0..4 {
        drop(k);
        k = make(id: i, bad: bad)?;
        if i == 1 { continue; }
        println(int: k.id + 1000);
    }
    println(int: k.id + 2000);
    return Ok(0);",
        "100 1000 0 1 1002 2 1003 2003 3 0 100 1000 0 1 90002",
    );
}

/// BUG-0272, REQ-CLEAN-0088, REQ-CG-0023
#[test]
fn an_owner_replaced_in_a_loop_is_released_once() {
    assert_runs(
        "loop",
        "    erg k = make(id: 100, bad: bad)?;
    erg i = 0;
    loop {
        k = make(id: i, bad: bad)?;
        if i == 3 { break; }
        println(int: k.id + 1000);
        i += 1;
    }
    println(int: k.id + 2000);
    return Ok(0);",
        "100 1000 0 1001 1 1002 2 2003 3 0 100 1000 0 1001 1 90002",
    );
}

/// BUG-0272, REQ-CLEAN-0088, REQ-CG-0023
#[test]
fn an_owner_handed_over_in_a_loop_takes_a_new_value_in_each_branch() {
    assert_runs(
        "branches",
        "    erg k = make(id: 100, bad: bad)?;
    erg i = 0;
    loop {
        if i == 3 { break; }
        end(node: dat k);
        if i == 1 { k = make(id: 30, bad: bad)?; } else { k = make(id: i, bad: bad)?; }
        i += 1;
        if i == 2 { continue; }
        println(int: k.id + 1000);
    }
    return Ok(0);",
        "7100 100 1000 7000 0 7030 30 1002 2 0 7100 100 1000 7000 0 7030 30 90002",
    );
}

/// BUG-0272, REQ-CLEAN-0088, REQ-CG-0023
#[test]
fn an_owner_replaced_in_nested_loops_is_released_once() {
    assert_runs(
        "nested",
        "    erg k = make(id: 100, bad: bad)?;
    for erg i: Int in 0..2 {
        for erg j: Int in 0..3 {
            k = make(id: i * 10 + j, bad: bad + 9)?;
            if j == 1 { break; }
        }
        println(int: k.id + 1000);
    }
    return Ok(0);",
        "100 0 1001 1 10 1011 11 0 100 0 1001 1 10 90011",
    );
}

/// BUG-0272, REQ-CLEAN-0088, REQ-CG-0023
#[test]
fn a_buffer_replaced_in_a_loop_is_released_once() {
    assert_runs(
        "buffer",
        "    erg bytes = buffer(id: 100, bad: bad)?;
    for erg i: Int in 0..4 {
        bytes = buffer(id: i, bad: bad)?;
        println(int: bytes[0] as Int);
    }
    println(int: bytes[0] as Int + 100);
    return Ok(0);",
        "0 1 2 3 103 0 0 1 90002",
    );
}

/// BUG-0272, REQ-CLEAN-0088, REQ-CG-0023
#[test]
fn a_scalar_replaced_in_a_loop_keeps_its_new_value() {
    assert_runs(
        "scalar",
        "    erg total = 5;
    for erg i: Int in 0..4 {
        total = number(value: total + i, bad: bad + 6)?;
        println(int: total);
    }
    return Ok(total);",
        "5 6 8 11 11 5 6 90008",
    );
}

/// BUG-0272, REQ-CG-0026, REQ-CLEAN-0084
#[test]
fn a_large_owner_replaced_where_paths_join_releases_its_block() {
    assert_runs(
        "large",
        "    erg k = large(id: 100, bad: bad)?;
    for erg i: Int in 0..4 {
        k = large(id: i, bad: bad)?;
        if i == 1 { continue; }
        println(int: k.node.id + 1000);
    }
    erg result = large(id: 50, bad: bad);
    case dat result {
        Result.Ok(taken) => {
            if bad > 0 { taken = large(id: 51, bad: bad)?; }
            println(int: taken.node.id + 2000);
        },
        Result.Err(_) => {},
    };
    return Ok(0);",
        "100 1000 0 1 1002 2 1003 50 2051 51 3 0 100 1000 0 1 90002",
    );
}

/// BUG-0273, REQ-CLEAN-0088, REQ-CLEAN-0035
#[test]
fn a_field_takes_the_payload_of_a_try() {
    assert_runs(
        "field",
        "    erg pair = Pair { node: make(id: 100, bad: bad)?, n: 1, };
    for erg i: Int in 0..3 {
        pair.node = make(id: i, bad: bad)?;
        pair.n = make(id: i + 50, bad: bad)?.id;
    }
    println(int: pair.node.id + pair.n * 100);
    return Ok(0);",
        "100 50 0 51 1 52 5202 2 0 100 50 0 51 1 90002",
    );
}

/// BUG-0273, REQ-CLEAN-0088, REQ-CLEAN-0035
#[test]
fn a_field_that_was_moved_takes_the_payload_of_a_try() {
    assert_runs(
        "moved field",
        "    erg pair = Pair { node: make(id: 100, bad: bad)?, n: 1, };
    erg old = pair.node;
    pair.node = make(id: 2, bad: bad)?;
    println(int: pair.node.id + old.id + 1000);
    return Ok(0);",
        "1102 100 2 0 100 90002",
    );
}

/// BUG-0273, REQ-CLEAN-0088, REQ-CLEAN-0035
#[test]
fn a_field_of_a_loan_takes_the_payload_of_a_try() {
    let source = format!(
        "{TYPES}
verb set(ins pair: Pair, erg bad: Int) -> Result[Int, Int] {{
    pair.node = make(id: 1, bad: bad)?;
    pair.node = make(id: 2, bad: bad)?;
    pair.n = 4;
    return Ok(1);
}}
verb run(erg bad: Int) -> Result[Int, Int] {{
    erg pair = Pair {{ node: make(id: 100, bad: bad)?, n: 1, }};
    set(pair: ins pair, bad: bad)?;
    println(int: pair.node.id + pair.n * 1000);
    return Ok(0);
}}
verb main() -> Int {{
    println(int: show(result: dat run(bad: 99)));
    println(int: show(result: dat run(bad: 2)));
    return 0;
}}
"
    );
    assert_prints("loan", &source, "100 1 4002 2 0 100 1 90002");
}
