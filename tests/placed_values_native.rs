//! A value that `place` puts in an arena is handed over: its old owner holds
//! nothing, and the value is released once (ADR-0134, ADR-0030).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Node` prints its number when it ends.
const TYPES: &str = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Pair { erg left: Node, erg right: Node, }
struct Large { pad: Array[u8, 70000], erg node: Node, }

perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } }

verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[3], }; }
verb large(erg id: Int) -> Large {
    return Large { pad: Array[u8, 70000](), node: node(id: id), };
}
"#;

fn assert_main_prints(label: &str, body: &str, expected: &str) {
    let source =
        format!("{TYPES}\nverb run() {{\n{body}\n}}\nverb main() -> Int {{ run(); return 0; }}\n");
    assert_prints(label, &source, expected);
}

/// BUG-0280, REQ-OWN-0092
#[test]
fn a_placed_binding_is_released_once() {
    assert_main_prints(
        "binding",
        "    erg arena = Arena[256]();
    erg first = node(id: 1);
    erg at = place(arena: ins arena, value: dat first);
    println(int: at.id + 10);
    first = node(id: 2);
    erg bytes = Buffer[4];
    bytes[3] = 7;
    erg held = place(arena: ins arena, value: dat bytes);
    println(int: held[3] as Int);",
        "11 7 1 2",
    );
}

/// BUG-0280, REQ-OWN-0092
#[test]
fn a_placed_field_leaves_the_rest_of_its_owner() {
    assert_main_prints(
        "field",
        "    erg arena = Arena[256]();
    erg pair = Pair { left: node(id: 1), right: node(id: 2), };
    erg at = place(arena: ins arena, value: dat pair.left);
    println(int: at.id + pair.right.id + 10);",
        "13 1 2",
    );
}

/// The heap block that a large value arrives in is freed once its bytes are
/// in the arena.
///
/// BUG-0280, REQ-OWN-0092, REQ-CLEAN-0084
#[test]
fn a_placed_large_value_leaves_its_block() {
    assert_main_prints(
        "large",
        "    erg arena = Arena[300000]();
    erg first = large(id: 1);
    erg at = place(arena: ins arena, value: dat first);
    erg other = place(arena: ins arena, value: dat large(id: 2));
    println(int: at.node.id + other.node.id + 10);",
        "13 2 1",
    );
}

/// BUG-0280, REQ-OWN-0092, REQ-CLEAN-0040
#[test]
fn a_placement_as_a_statement_ends_its_value() {
    assert_main_prints(
        "statement",
        "    erg arena = Arena[256]();
    erg held = node(id: 1);
    for erg i: Int in 0..2 {
        place(arena: ins arena, value: dat held);
        held = node(id: i + 2);
    }",
        "1 2 3",
    );
}

/// A scalar, an enum, an array and a `Buffer` are placed like a struct.
///
/// BUG-0280, REQ-OWN-0092
#[test]
fn a_value_of_every_kind_is_placed() {
    assert_main_prints(
        "kinds",
        "    erg arena = Arena[4096]();
    erg small = place(arena: ins arena, value: 7u8);
    erg number = place(arena: ins arena, value: 2000000000);
    erg yes = place(arena: ins arena, value: true);
    println(int: if yes { number + (small as Int) } else { 0 });
    erg maybe = place(arena: ins arena, value: dat Option[Node].Some(node(id: 1)));
    case abs maybe { Option.Some(n) => { println(int: n.id + 10); }, Option.None => { }, };
    erg row = place(arena: ins arena, value: dat Array[Int, 3]());
    row[2] = 5;
    println(int: row[2]);",
        "2000000007 11 5 1",
    );
}
