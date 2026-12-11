//! A struct, an array or an enum that moves out of a field is held by its new
//! owner, not in the storage of the old one (ADR-0125). The old owner writes,
//! releases or frees that storage while the new owner lives.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Node` prints its number when it ends. `Small` is held in the frame and
/// `Large` in a heap block.
const TYPES: &str = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Small { erg node: Node, erg maybe: Option[Node], erg list: Array[Option[Node], 2], k: Int, }
struct Large { pad: Array[u8, 70000], erg node: Node, erg maybe: Option[Node], k: Int, }

perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } }

verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[3], }; }
verb small(erg id: Int) -> Small {
    return Small {
        node: node(id: id), maybe: Option[Node].Some(node(id: id + 1)),
        list: Array[Option[Node], 2](), k: 1,
    };
}
verb large(erg id: Int) -> Large {
    return Large {
        pad: Array[u8, 70000](), node: node(id: id), maybe: Option[Node].Some(node(id: id + 1)),
        k: 1,
    };
}
verb id(abs maybe: Option[Node]) -> Int {
    return case abs maybe { Option.Some(n) => n.id, Option.None => -1, };
}
"#;

fn assert_main_prints(label: &str, body: &str, expected: &str) {
    let source =
        format!("{TYPES}\nverb run() {{\n{body}\n}}\nverb main() -> Int {{ run(); return 0; }}\n");
    assert_prints(label, &source, expected);
}

/// BUG-0282, REQ-CG-0034
#[test]
fn a_binding_keeps_its_value_when_the_field_is_written_again() {
    assert_main_prints(
        "binding",
        "    erg s = small(id: 10);
    erg a = s.maybe;
    s.maybe = Option[Node].Some(node(id: 20));
    erg b = s.node;
    s.node = node(id: 30);
    println(int: id(maybe: abs a) * 100 + id(maybe: abs s.maybe));
    println(int: b.id * 100 + s.node.id);",
        "1120 1030 10 11 20 30",
    );
}

/// BUG-0282, REQ-CG-0034
#[test]
fn a_binding_keeps_its_value_when_the_old_owner_ends() {
    assert_main_prints(
        "ended",
        "    erg l = large(id: 10);
    erg a = l.maybe;
    erg b = l.node;
    drop(l);
    println(int: id(maybe: abs a) * 100 + b.id);
    erg m = large(id: 20);
    erg c = m.maybe;
    m = large(id: 30);
    println(int: id(maybe: abs c));",
        "1110 20 21 21 31 30 10 11",
    );
}

/// BUG-0282, REQ-CG-0034
#[test]
fn a_returned_field_is_copied_out_before_its_owner_is_released() {
    let source = format!(
        "{TYPES}
verb from_large(dat l: Large) -> Node {{ return l.node; }}
verb maybe_from_large(dat l: Large) -> Option[Node] {{ return l.maybe; }}
verb from_small(dat s: Small) -> Option[Node] {{ return s.maybe; }}
verb list_from_small(dat s: Small) -> Array[Option[Node], 2] {{ return s.list; }}
verb main() -> Int {{
    erg a = from_large(l: dat large(id: 10));
    println(int: a.id);
    erg b = maybe_from_large(l: dat large(id: 20));
    println(int: id(maybe: abs b));
    erg c = from_small(s: dat small(id: 30));
    println(int: id(maybe: abs c));
    erg s = small(id: 40);
    s.list[1] = Option[Node].Some(node(id: 50));
    erg d = list_from_small(s: dat s);
    println(int: id(maybe: abs d[1]) + id(maybe: abs d[0]));
    return 0;
}}
"
    );
    assert_prints("returned", &source, "11 10 20 21 30 31 41 40 49 50 31 21 10");
}

/// The value of an arm of an `if` or a `case` leaves the storage of its owner
/// at the end of the arm.
///
/// BUG-0282, REQ-CG-0034
#[test]
fn the_value_of_an_arm_outlives_its_owner() {
    assert_main_prints(
        "arms",
        "    erg s = small(id: 10);
    erg a = if s.k == 1 { s.node } else { s.node };
    s.node = node(id: 20);
    println(int: a.id);
    erg b = case s.k { 1 => s.maybe, _ => s.maybe, };
    s.maybe = Option[Node].None;
    println(int: id(maybe: abs b));
    erg c = if s.k == 1 { erg inner = large(id: 30); inner.node } else { node(id: 5) };
    println(int: c.id);
    erg d = case s.k { 1 => { erg held = large(id: 40); held.maybe; }, _ => Option[Node].None, };
    println(int: id(maybe: abs d));",
        "10 11 31 30 40 41 41 30 11 10 20",
    );
}

/// BUG-0282, REQ-CG-0034
#[test]
fn an_assignment_in_a_loop_takes_the_value_over() {
    assert_main_prints(
        "loop",
        "    erg kept = Option[Node].None;
    erg round = 0;
    loop {
        if round == 3 { break; }
        erg l = large(id: round * 10 + 10);
        kept = l.maybe;
        round += 1;
    }
    println(int: id(maybe: abs kept));",
        "10 11 20 21 30 31 31",
    );
}
