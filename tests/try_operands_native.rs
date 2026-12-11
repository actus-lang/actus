//! The payload that a `?` takes out of a binding or a field is released once,
//! whichever way the `?` leaves (ADR-0016).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Node` prints its number when it ends; `load` fails with a node for the
/// number 2.
const TYPES: &str = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Held { erg r: Result[Node, Node], erg last: Node, n: Int, }
struct Large { pad: Array[u8, 70000], erg r: Result[Node, Node], }

perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } }

verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[3], }; }
verb load(erg id: Int) -> Result[Node, Node] {
    if id == 2 { return Err(node(id: id)); }
    return Ok(node(id: id));
}
"#;

/// Runs `body`, the statements of a verb that takes `id`, with 1 and with 2.
fn assert_runs(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{TYPES}\nverb run(erg id: Int) -> Result[Int, Node] {{\n{body}\n}}\n\
         verb show(erg id: Int) {{\n    erg result = run(id: id);\n    \
         println(int: case dat result {{ Result.Ok(n) => n, Result.Err(e) => e.id + 90000, }});\n}}\n\
         verb main() -> Int {{ show(id: 1); show(id: 2); return 0; }}\n"
    );
    assert_prints(label, &source, expected);
}

/// BUG-0281, REQ-OWN-0093
#[test]
fn a_binding_gives_its_payload_once() {
    assert_runs(
        "binding",
        "    erg r = load(id: id);
    erg first = r?;
    r = load(id: 5);
    erg second = r?;
    return Ok(first.id * 10 + second.id);",
        "5 1 15 2 90002",
    );
}

/// BUG-0281, REQ-OWN-0093, REQ-CLEAN-0083
#[test]
fn a_binding_gives_a_discarded_payload_once() {
    assert_runs(
        "discarded",
        "    erg r = load(id: id);
    r?;
    return Ok(7);",
        "1 7 2 90002",
    );
}

/// The payload leaves the field: what the field is given afterwards is another
/// value, and the owner that is left is released without the field.
///
/// BUG-0281, REQ-OWN-0093, REQ-CG-0034
#[test]
fn a_field_gives_its_payload_once() {
    assert_runs(
        "field",
        "    erg held = Held { r: load(id: id), last: node(id: 30), n: 1, };
    erg first = held.r?;
    held.r = load(id: 40);
    return Ok(first.id * 10 + held.n);",
        "1 30 40 11 30 2 90002",
    );
}

/// BUG-0281, REQ-OWN-0093, REQ-CG-0034
#[test]
fn a_returned_field_outlives_the_block_of_its_owner() {
    assert_runs(
        "returned",
        "    erg held = Large { pad: Array[u8, 70000](), r: load(id: id), };
    erg value = if id == 1 { erg first = held.r?; first } else { held.r? };
    return Ok(value.id);",
        "1 1 2 90002",
    );
}
