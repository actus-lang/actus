//! What happens to owners when the program runs: where they end, what a buffer and an arena hold,
//! and how a box is built. Each program is made by both lowerings, from the syntax tree and from
//! MIRA (ADR-0148, step M3), on every back end that is built in.
#![cfg(all(unix, debug_assertions))]

#[path = "codegen/both_lowerings.rs"]
mod both_lowerings;

use both_lowerings::{assert_stops, assert_writes};

/// A type whose end writes its number.
const LEAF: &str = "struct Leaf { erg id: Int, }
perform Drop for Leaf { verb drop(ins self: Leaf) { println(int: self.id); self.id = 0; } }
verb leaf(erg id: Int) -> Leaf { return Leaf { id: id, }; }
";

fn assert_leaves(source: &str, expected: &str) {
    assert_writes(&format!("{LEAF}{source}"), expected);
}

/// REQ-CG-0112, REQ-CG-0125
#[test]
fn a_contract_runs_before_the_parts_end() {
    let source = "struct Pair { erg left: Leaf, erg right: Leaf, erg n: Int, }
struct Outer { erg first: Pair, erg second: Leaf, erg tail: Option[Leaf], }
perform Drop for Outer { verb drop(ins self: Outer) { println(int: 1000 + self.first.n); } }
verb pair(erg id: Int) -> Pair { return Pair { left: leaf(id: id), right: leaf(id: id + 1), n: id, }; }
verb main() {
    erg outer = Outer { first: pair(id: 10), second: leaf(id: 12), tail: Option[Leaf].Some(leaf(id: 13)), };
    println(int: outer.second.id);
}
";
    assert_leaves(source, "12\n1010\n13\n12\n11\n10\n");
}

/// REQ-CG-0112, REQ-CG-0125
#[test]
fn an_enum_ends_the_payload_that_it_holds() {
    let source = "enum Shape { Dot, One(Leaf), Two(Int, Leaf, Leaf), Many(Array[Leaf, 2]), }
verb shape(erg k: Int) -> Shape {
    if k == 0 { return Shape.Dot; }
    if k == 1 { return Shape.One(leaf(id: 20)); }
    if k == 2 { return Shape.Two(5, leaf(id: 21), leaf(id: 22)); }
    return Shape.Many(Array[Leaf, 2]());
}
verb main() { for erg k: Int in 0..4 { erg shape = shape(k: k); println(int: 100 + k); } }
";
    assert_leaves(source, "100\n101\n20\n102\n22\n21\n103\n0\n0\n");
}

/// REQ-CG-0125
#[test]
fn an_array_ends_its_last_element_first() {
    let source = "verb main() {
    erg row = Array[Leaf, 3]();
    row[0].id = 40;
    row[2].id = 42;
    erg rows = Array[Array[Leaf, 2], 2]();
    rows[1][0].id = 45;
    println(int: 8);
}
";
    assert_leaves(source, "8\n0\n45\n0\n0\n42\n0\n40\n");
}

/// REQ-CG-0112, REQ-CG-0125
#[test]
fn what_is_left_of_an_owner_ends_part_by_part() {
    let source = "struct Pair { erg left: Leaf, erg right: Leaf, erg n: Int, }
verb pair(erg id: Int) -> Pair { return Pair { left: leaf(id: id), right: leaf(id: id + 1), n: id, }; }
verb gone(dat leaf: Leaf) { println(int: 300 + leaf.id); }
verb late(erg early: Bool) { erg one = leaf(id: 5); if early { drop(one); } println(int: 6); }
verb main() {
    { erg parts = pair(id: 30); gone(leaf: dat parts.left); println(int: 9); }
    { erg parts = pair(id: 50); parts.left = leaf(id: 55); parts = pair(id: 60); println(int: 7); }
    late(early: true);
    late(early: false);
}
";
    let expected = "330\n30\n9\n31\n50\n51\n55\n7\n61\n60\n5\n6\n5\n6\n";
    assert_leaves(source, expected);
}

/// REQ-CG-0112, REQ-CG-0121, REQ-CG-0125
#[test]
fn a_large_owner_ends_once_wherever_it_went() {
    let source = "struct Big { erg numbers: Array[i64, 9000], erg leaf: Leaf, erg other: Option[Leaf], }
verb big(erg id: Int) -> Big {
    return Big { numbers: Array[i64, 9000](), leaf: leaf(id: id), other: Option[Leaf].Some(leaf(id: id + 1)), };
}
verb passed(dat big: Big) -> Big { big.numbers[8999] = 5; return big; }
verb picked(erg first: Bool, dat x: Big, dat y: Big) -> Big { if first { return x; } return y; }
verb main() {
    erg made = passed(big: dat big(id: 1));
    println(value: made.numbers[8999]);
    made = picked(first: false, x: dat made, y: dat big(id: 3));
    println(int: made.leaf.id);
    drop(made);
    println(int: 9);
}
";
    assert_leaves(source, "5\n2\n1\n3\n4\n3\n9\n");
}

/// REQ-CG-0021, REQ-CG-0117
#[test]
fn a_buffer_is_read_written_grown_and_observed() {
    let source = "struct Held { abs bytes: Buffer, erg n: Int, }
struct Own { erg a: Buffer, erg b: Buffer, erg c: Option[Buffer], }
verb first(abs bytes: Buffer) -> Int { return bytes[0] as Int; }
verb grow(ins bytes: Buffer, erg n: Int) {
    for erg i: Int in 0..n { append(handle: ins bytes, byte: i as u8); }
    bytes[0] = 99;
}
verb tail(abs bytes: Buffer) -> abs Buffer { return raw_slice(buffer: abs bytes, start: 1, length: 2); }
verb field(abs own: Own) -> abs Buffer { return own.b; }
verb own(erg k: u8) -> Own {
    erg a = Buffer[2]; a[0] = k;
    erg b = Buffer[3]; b[2] = k;
    erg c = Buffer[1]; c[0] = k + 1;
    return Own { a: a, b: b, c: Option[Buffer].Some(c), };
}
verb main() {
    erg x = Buffer[2];
    x[0] = 1;
    grow(bytes: ins x, n: 20);
    println(int: first(bytes: abs x));
    println(int: buffer_length(buffer: abs x));
    erg held = Held { bytes: x, n: 3, };
    println(int: held.bytes[7] as Int + held.n);
    abs seen = ref tail(bytes: abs x);
    println(int: seen[1] as Int + buffer_length(buffer: abs seen));
    erg own = own(k: 4);
    println(int: field(own: abs own)[2] as Int);
    case own.c { Option.Some(c) => { println(int: c[0] as Int); }, Option.None => {}, };
    own.a = Buffer[9];
    println(int: buffer_length(buffer: abs own.a));
}
";
    assert_writes(source, "99\n22\n8\n2\n4\n5\n9\n");
}

/// REQ-CG-0124, REQ-CLEAN-0068
#[test]
fn an_arena_holds_values_and_is_emptied_for_new_ones() {
    let source = "struct Held { erg arena: Arena[64], erg n: Int, }
struct Wide { erg small: u8, erg wide: i128, }
verb fill(ins held: Held) {
    erg placed = place(arena: ins held.arena, value: dat leaf(id: 2));
    println(int: placed.id + held.n);
}
verb main() {
    erg held = Held { arena: Arena[64](), n: 70, };
    fill(held: ins held);
    erg arena = Arena[64]();
    for erg i: Int in 0..3 {
        erg byte = place(arena: ins arena, value: 7u8);
        erg wide = place(arena: ins arena, value: dat Wide { small: byte, wide: i as i128, });
        erg one = place(arena: ins arena, value: dat leaf(id: i));
        println(int: one.id + (wide.wide as Int) + (wide.small as Int));
        drop(one);
        arena = Arena[64]();
    }
}
";
    assert_leaves(source, "72\n2\n7\n0\n9\n1\n11\n2\n");
}

/// REQ-CG-0117, REQ-CG-0124
#[test]
fn an_arena_or_a_buffer_without_room_stops_the_program() {
    let arena = "erg arena = Arena[16](); erg one = place(arena: ins arena, value: 1i64); \
erg two = place(arena: ins arena, value: 2u8); \
erg more = place(arena: ins arena, value: Array[i64, 1]());";
    assert_stops(arena, "arena capacity exceeded", "place(arena: ins arena, value: Array");
    let buffer = "erg bytes = Buffer[2]; erg at = buffer_length(buffer: abs bytes); bytes[at] = 1;";
    assert_stops(buffer, "index out of bounds", "bytes[at]");
}
