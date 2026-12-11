//! A verb that gives a participant lent with `ins` a new value as a whole ends
//! the value it held before (ADR-0125).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Node` prints its number when it ends.
const TYPES: &str = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Large { pad: Array[u8, 70000], erg node: Node, }

perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } }

verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[3], }; }
verb large(erg id: Int) -> Large {
    return Large { pad: Array[u8, 70000](), node: node(id: id), };
}
"#;

fn assert_main_prints(label: &str, verbs: &str, body: &str, expected: &str) {
    let source = format!(
        "{TYPES}{verbs}\nverb run() {{\n{body}\n}}\nverb main() -> Int {{ run(); return 0; }}\n"
    );
    assert_prints(label, &source, expected);
}

/// BUG-0274, REQ-CLEAN-0089
#[test]
fn a_lent_struct_ends_its_old_value() {
    assert_main_prints(
        "struct",
        "verb set(ins at: Node) { at = node(id: 5); at = Node { id: at.id + 1, bytes: Buffer[4], }; }
verb twice(ins at: Node) { set(at: ins at); at = node(id: 7); }",
        "    erg held = node(id: 100);
    twice(at: ins held);
    println(int: held.id + 1000);",
        "100 5 6 1007 7",
    );
}

/// BUG-0274, REQ-CLEAN-0089, REQ-CLEAN-0084
#[test]
fn a_lent_large_struct_ends_its_old_value() {
    assert_main_prints(
        "large",
        "verb set(ins at: Large) {
    at = large(id: 5);
    at = Large { pad: Array[u8, 70000](), node: node(id: at.node.id + 1), };
}",
        "    erg held = large(id: 100);
    set(at: ins held);
    println(int: held.node.id + 1000);",
        "100 5 1006 6",
    );
}

/// BUG-0274, REQ-CLEAN-0089
#[test]
fn a_lent_buffer_ends_its_old_bytes() {
    assert_main_prints(
        "buffer",
        "verb set(ins at: Buffer) { at = Buffer[5]; at = Buffer[6]; at[5] = 9; }",
        "    erg held = Buffer[2];
    set(at: ins held);
    println(int: held[5] as Int);",
        "9",
    );
}

/// BUG-0274, REQ-CLEAN-0089
#[test]
fn a_lent_enum_ends_its_old_value() {
    assert_main_prints(
        "enum",
        "verb set(ins at: Option[Node], ins bytes: Option[Buffer]) {
    at = Option[Node].Some(node(id: 5));
    at = Option[Node].None;
    at = Option[Node].Some(node(id: 6));
    bytes = Option[Buffer].Some(Buffer[4]);
}
verb fail(ins at: Result[Node, Int]) { at = Err(4); at = Ok(node(id: 9)); }",
        "    erg held = Option[Node].Some(node(id: 100));
    erg bytes = Option[Buffer].Some(Buffer[1]);
    set(at: ins held, bytes: ins bytes);
    println(int: 1000);
    erg result: Result[Node, Int] = Ok(node(id: 200));
    fail(at: ins result);",
        "100 5 1000 200 9 6",
    );
}

/// BUG-0274, REQ-CLEAN-0089
#[test]
fn a_lent_array_ends_its_old_elements() {
    assert_main_prints(
        "array",
        "verb set(ins at: Array[Option[Node], 2]) { at = Array[Option[Node], 2](); }",
        "    erg held = Array[Option[Node], 2]();
    held[0] = Option[Node].Some(node(id: 1));
    held[1] = Option[Node].Some(node(id: 2));
    set(at: ins held);
    println(int: 1000);",
        "2 1 1000",
    );
}

/// BUG-0274, REQ-CLEAN-0089
#[test]
fn a_lent_participant_of_a_generic_verb_ends_its_old_value() {
    assert_main_prints(
        "generic",
        "verb set[T](ins at: T, dat value: T) { at = value; }",
        "    erg held = node(id: 100);
    erg next = node(id: 3);
    set(at: ins held, value: dat next);
    println(int: held.id + 1000);
    erg bytes = Buffer[3];
    erg longer = Buffer[4];
    set(at: ins bytes, value: dat longer);
    bytes[3] = 8;
    println(int: bytes[3] as Int);
    erg total = 4;
    erg other = 5;
    set(at: ins total, value: dat other);
    println(int: total);",
        "100 1003 8 5 3",
    );
}

/// BUG-0274, REQ-CLEAN-0089, REQ-CLEAN-0088
#[test]
fn a_lent_participant_replaced_in_a_loop_ends_each_value() {
    assert_main_prints(
        "loop",
        "verb attempt(erg id: Int) -> Result[Node, Int] {
    if id == 2 { return Err(2); }
    return Ok(node(id: id));
}
verb set(ins at: Node) -> Result[Int, Int] {
    for erg i: Int in 0..4 { at = attempt(id: i)?; }
    return Ok(0);
}",
        "    erg held = node(id: 100);
    erg result = set(at: ins held);
    println(int: held.id + 1000);
    println(int: case dat result { Result.Ok(n) => n, Result.Err(n) => n + 90000, });",
        "100 0 1001 90002 1",
    );
}
