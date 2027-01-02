//! Arenas that end, are replaced and are refilled, at run time (ADR-0030).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const TYPES: &str = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Plain { id: Int, pad: Int, }
struct Both { erg node: Node, erg number: Int, }
struct Scene { erg nodes: Arena[64], erg number: Int, }

perform Drop for Node { verb drop(ins self: Node) { println(int: self.id + 100); } }

verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[3], }; }
verb plain(erg id: Int) -> Plain { return Plain { id: id, pad: 0, }; }
verb give(dat arena: Arena[64]) -> Arena[64] { return arena; }
"#;

fn assert_main_prints(label: &str, body: &str, expected: &str) {
    let source =
        format!("{TYPES}\nverb run() {{\n{body}\n}}\nverb main() -> Int {{ run(); return 0; }}\n");
    assert_prints(label, &source, expected);
}

/// An `Arena[N]()` that replaces an arena empties it, so every turn of a loop has the whole
/// capacity: 64 bytes hold eight values of eight bytes.
///
/// REQ-CLEAN-0068
#[test]
fn a_replaced_arena_is_empty_in_every_turn() {
    assert_main_prints(
        "turns",
        "    erg arena = Arena[64]();
    erg scene = Scene { nodes: Arena[64](), number: 1, };
    erg sum = 0;
    for erg turn: Int in 0..20 {
        arena = Arena[64]();
        scene.nodes = Arena[64]();
        for erg i: Int in 0..8 {
            erg x = place(arena: ins arena, value: dat plain(id: i));
            erg y = place(arena: ins scene.nodes, value: dat plain(id: i));
            sum += x.id + y.id + scene.number;
        }
    }
    println(int: sum);
    for erg turn: Int in 0..3 {
        drop(arena);
        arena = Arena[64]();
        erg x = place(arena: ins arena, value: dat node(id: turn));
        println(int: x.id);
    }",
        "1280 0 100 1 101 2 102",
    );
}

/// An arena that moved away keeps its storage, and the binding gets another one.
///
/// REQ-CLEAN-0068
#[test]
fn an_arena_that_moved_is_not_the_one_that_replaces_it() {
    assert_main_prints(
        "moved",
        "    erg arena = Arena[64]();
    erg x = place(arena: ins arena, value: dat plain(id: 1));
    erg other = arena;
    arena = Arena[64]();
    erg y = place(arena: ins arena, value: dat plain(id: 2));
    println(int: x.id * 10 + y.id);
    arena = give(arena: dat other);
    erg z = place(arena: ins arena, value: dat plain(id: 3));
    println(int: z.id);
    erg scene = Scene { nodes: Arena[64](), number: 1, };
    erg out = scene.nodes;
    scene.nodes = Arena[64]();
    erg p = place(arena: ins scene.nodes, value: dat plain(id: 4));
    erg q = place(arena: ins out, value: dat plain(id: 5));
    println(int: p.id * 10 + q.id);",
        "12 3 45",
    );
}

/// What a lent arena holds stays, whatever the verb places in it.
///
/// REQ-VIEW-0117, REQ-VIEW-0077
#[test]
fn a_lent_arena_comes_back_with_its_values() {
    let verbs = "verb scratch(ins arena: Arena[256]) { \
        erg x = place(arena: ins arena, value: dat node(id: 7)); println(int: x.id); }";
    let source = format!(
        "{TYPES}\n{verbs}\nverb main() -> Int {{ erg arena = Arena[256](); \
         erg x = place(arena: ins arena, value: dat node(id: 1)); \
         scratch(arena: ins arena); scratch(arena: ins arena); println(int: x.id); return 0; }}\n"
    );
    assert_prints("lent", &source, "7 107 7 107 1 101");
}

/// A placed value that is moved into a field, a payload, an element, a field of a lent
/// participant or a struct that a verb returns is copied out of its arena: after the arena is
/// emptied and filled again, or has ended, the copy reads what it was given, and its `Buffer` is
/// released once.
///
/// REQ-OWN-0103
#[test]
fn a_copy_out_of_an_arena_outlives_it() {
    let source = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Box1 { erg n: Node, k: Int, }
enum Kind { One(Node), Two, }
perform Drop for Node { verb drop(ins self: Node) { println(int: self.id + 100); } }
verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[3], }; }
verb fill(ins a: Arena[256], ins into: Box1) { erg x = place(arena: ins a, value: dat node(id: 6)); into.n = x; }
verb made() -> Box1 { erg a = Arena[256](); erg x = place(arena: ins a, value: dat node(id: 7)); return Box1 { n: x, k: 1, }; }
verb run() {
    erg a = Arena[256]();
    erg x1 = place(arena: ins a, value: dat node(id: 1));
    erg y1 = Box1 { n: x1, k: 1, };
    erg x2 = place(arena: ins a, value: dat node(id: 2));
    erg y2 = Option[Node].Some(x2);
    erg x3 = place(arena: ins a, value: dat node(id: 3));
    erg y3 = Kind.One(x3);
    erg x4 = place(arena: ins a, value: dat node(id: 4));
    erg y4 = Array[Option[Node], 2](); y4[1] = Option[Node].Some(x4);
    erg x5 = place(arena: ins a, value: dat node(id: 5));
    erg y5 = Box1 { n: node(id: 50), k: 1, }; y5.n = x5;
    erg y6 = Box1 { n: node(id: 60), k: 1, }; fill(a: ins a, into: ins y6);
    a = Arena[256]();
    for erg i in 0..6 { erg q = place(arena: ins a, value: Box1 { n: Node { id: 9, bytes: Buffer[3], }, k: 9, }); drop(q); }
    drop(a);
    erg y7 = made();
    println(int: y1.n.id);
    println(int: case abs y2 { Option.Some(n) => n.id, Option.None => 0, });
    println(int: case abs y3 { Kind.One(n) => n.id, Kind.Two => 0, });
    println(int: case abs y4[1] { Option.Some(n) => n.id, Option.None => 0, });
    println(int: y5.n.id + y6.n.id + y7.n.id);
}
verb main() -> Int { run(); return 0; }
"#;
    assert_prints(
        "copied-out",
        source,
        "150 160 109 109 109 109 109 109 1 2 3 4 18 107 106 105 104 103 102 101",
    );
}

/// GitHub issue #348: a placed value that a holder takes, from its own arena or from another one, by
/// name, as a placement, an arm or a payload, in a literal, by an assignment or through an `ins`
/// holder, is copied into the holder: after the arena is emptied and filled again, the copy reads
/// what it was given and its `Buffer` is released once.
///
/// REQ-OWN-0048, REQ-OWN-0103
#[test]
fn a_holder_keeps_the_copy_when_its_arena_is_filled_again() {
    let source = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Kept { erg n: Node, erg a: Arena[64], }
struct Row { erg xs: Array[Option[Node], 2], erg a: Arena[64], }
struct Deep { erg n: Option[Node], erg a: Arena[64], }
perform Drop for Node { verb drop(ins self: Node) { println(int: self.id + 100); } }
verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[3], }; }
verb refill(ins a: Arena[64]) { for erg i in 0..2 { erg q = place(arena: ins a, value: dat node(id: 90 + i)); drop(q); } }
verb lent(ins h: Kept) { erg x = place(arena: ins h.a, value: dat node(id: 7)); h.n = x; }
verb run(erg k: Int) {
    erg one = Arena[64]();
    erg x = place(arena: ins one, value: dat node(id: 1));
    erg h = Kept { n: x, a: one, };
    h.a = Arena[64](); refill(a: ins h.a);
    println(int: h.n.id);
    h.n = place(arena: ins h.a, value: dat node(id: 2));
    h.a = Arena[64](); refill(a: ins h.a);
    println(int: h.n.id);
    lent(h: ins h);
    h.a = Arena[64](); refill(a: ins h.a);
    println(int: h.n.id);
    erg y = place(arena: ins h.a, value: dat node(id: 3));
    h.n = if k == 1 { y } else { node(id: 4) };
    h.a = Arena[64](); refill(a: ins h.a);
    println(int: h.n.id);
}
verb others(erg k: Int) {
    erg one = Arena[64]();
    erg x = place(arena: ins one, value: dat node(id: 11));
    erg h = Kept { n: x, a: Arena[64](), };
    one = Arena[64](); refill(a: ins one);
    println(int: h.n.id);
    erg d = Deep { n: Option[Node].Some(place(arena: ins one, value: dat node(id: 12))), a: one, };
    d.a = Arena[64](); refill(a: ins d.a);
    println(int: case abs d.n { Option.Some(n) => n.id, Option.None => 0, });
    erg two = Arena[64]();
    erg c = Kept { n: case k { 1 => place(arena: ins two, value: dat node(id: 13)), _ => node(id: 14), }, a: two, };
    c.a = Arena[64](); refill(a: ins c.a);
    println(int: c.n.id);
}
verb main() -> Int { run(k: 1); run(k: 2); others(k: 1); others(k: 2); return 0; }
"#;
    let one_turn = "190 191 1 101 190 191 2 102 190 191 7";
    let others = "190 191 11 190 191 12 190 191";
    assert_prints(
        "kept-by-a-holder",
        source,
        &format!(
            "{one_turn} 107 190 191 3 103 {one_turn} 103 107 190 191 4 104 \
             {others} 13 113 112 111 {others} 14 114 112 111"
        ),
    );
}

/// GitHub issue #356: an element keeps the copy of a placed value after the arena of a turn, of a
/// verb or of either arm has ended and was filled again. Each `Buffer` is released once, that of the
/// last element first.
///
/// REQ-OWN-0103, REQ-CLEAN-0033
#[test]
fn an_element_keeps_the_copy_after_its_arena_ended() {
    let source = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Slot { erg held: Option[Node], number: Int, }
struct Table { erg slots: Array[Slot, 2], }
perform Drop for Node { verb drop(ins self: Node) { println(int: self.id + 100); } }
verb slot(erg id: Int) -> Slot { return Slot { held: Option[Node].Some(Node { id: id, bytes: Buffer[3], }), number: id, }; }
verb refill(ins a: Arena[128]) { erg q = place(arena: ins a, value: dat slot(id: 90)); drop(q); }
verb lent(ins slots: Array[Slot, 2]) { erg a = Arena[128](); erg x = place(arena: ins a, value: dat slot(id: 5)); slots[0] = x; }
verb show(abs slot: Slot) { println(int: slot.number); println(int: case abs slot.held { Option.Some(n) => n.id, Option.None => 0, }); }
verb run(erg k: Int) {
    erg table = Table { slots: Array[Slot, 2](), };
    for erg i in 0..2 {
        erg a = Arena[128]();
        erg x = place(arena: ins a, value: dat slot(id: i + 1));
        table.slots[i] = x;
        a = Arena[128](); refill(a: ins a);
    }
    show(slot: abs table.slots[0]); show(slot: abs table.slots[1]);
    lent(slots: ins table.slots);
    show(slot: abs table.slots[0]);
    erg a = Arena[128](); erg b = Arena[128]();
    erg x = place(arena: ins a, value: dat slot(id: 7)); erg y = place(arena: ins b, value: dat slot(id: 8));
    table.slots[1] = if k == 1 { drop(y); x } else { drop(x); y };
    a = Arena[128](); b = Arena[128](); refill(a: ins a); refill(a: ins b);
    show(slot: abs table.slots[1]);
}
verb main() -> Int { run(k: 1); run(k: 2); return 0; }
"#;
    let shared = "190 190 1 1 2 2 101 5 5";
    assert_prints(
        "kept-by-an-element",
        source,
        &format!("{shared} 108 102 190 190 7 7 107 105 {shared} 107 102 190 190 8 8 108 105"),
    );
}

/// An owner that got its arena on one path of a branch places into it after the branch, on both
/// paths, and what the arenas hold is released once.
///
/// REQ-CLEAN-0099
#[test]
fn an_owner_places_into_the_arena_that_its_path_gave() {
    let source = format!(
        r#"{TYPES}
verb run(erg k: Int) {{
    erg one = Arena[64]();
    erg x = place(arena: ins one, value: dat node(id: k));
    erg a = Arena[64]();
    if k == 1 {{ erg t = a; a = one; one = t; }}
    erg y = place(arena: ins a, value: dat node(id: k + 10));
    println(int: x.id + y.id);
    drop(x);
    drop(y);
    erg b = case k {{ 1 => one, _ => {{ one = Arena[64](); Arena[64](); }}, }};
    erg z = place(arena: ins b, value: dat node(id: k + 20));
    println(int: z.id);
}}
verb main() -> Int {{ run(k: 1); run(k: 2); return 0; }}
"#
    );
    assert_prints("path-arenas", &source, "12 101 111 21 121 14 102 112 22 122");
}

/// GitHub issue #318: what has left a placed value is released by its new owner, once, after the
/// arena ended.
/// REQ-OWN-0100
#[test]
fn a_part_that_left_a_placed_value_outlives_the_arena() {
    assert_main_prints(
        "left-part",
        "    erg arena = Arena[64]();
    for erg turn: Int in 0..2 {
        erg held = place(arena: ins arena, value: dat Option[Node].Some(node(id: turn)));
        erg kept = held;
        println(int: 7);
        drop(kept);
        arena = Arena[64]();
    }
    erg pair = place(arena: ins arena, value: dat Both { node: node(id: 5), number: 1, });
    erg left = pair.node;
    arena = Arena[64]();
    println(int: left.id);",
        "7 100 7 101 5 105",
    );
}

/// GitHub issue #316: a holder of an arena takes the value of a conditional.
/// REQ-OWN-0124
#[test]
fn a_holder_literal_takes_the_value_of_a_conditional() {
    assert_main_prints(
        "holder-conditional",
        "    for erg turn: Int in 0..2 {
        erg scene = Scene {
            nodes: case turn { 0 => Arena[64](), _ => Arena[64](), },
            number: if turn == 0 { 2 } else { 3 },
        };
        erg x = place(arena: ins scene.nodes, value: dat plain(id: 9));
        println(int: scene.number + x.id);
    }",
        "11 12",
    );
}

/// GitHub issue #340: an arena that comes back to an owner that had it before has had a living
/// owner the whole time, so what is placed in it lives on.
///
/// REQ-CLEAN-0099, REQ-CLEAN-0068
#[test]
fn an_arena_that_comes_back_keeps_its_values() {
    assert_main_prints(
        "back",
        "    erg first = Arena[64]();
    erg second = Arena[64]();
    erg third = Arena[64]();
    erg x = place(arena: ins first, value: dat plain(id: 2));
    second = first;
    first = second;
    println(int: x.id);
    third = first; first = third; second = Arena[64]();
    erg y = place(arena: ins second, value: dat node(id: 7));
    third = second; second = first; first = third;
    erg z = place(arena: ins first, value: dat plain(id: 5));
    second = case x.id { 2 => second, _ => second, };
    println(int: x.id * 100 + y.id * 10 + z.id);",
        "2 275 107",
    );
}

/// The storage of an arena is aligned for 16 bytes, so a number of 128 bits is placed at an address
/// that is aligned for it, wherever the arena lies in the frame.
///
/// REQ-CG-0124
#[test]
fn a_number_of_128_bits_is_aligned_in_an_arena() {
    let source = "struct Wide { erg small: u8, erg wide: i128, }
verb run(erg n: Int) {
    erg first = Arena[24](); erg before = place(arena: ins first, value: 3u8);
    erg arena = Arena[64]();
    erg placed = place(arena: ins arena, value: dat Wide { small: before, wide: n as i128, });
    erg copied = Wide { small: placed.small, wide: placed.wide * 2i128, };
    erg wide = copied.wide;
    println(int: wide as Int);
}
verb main() -> Int { run(n: 5); run(n: 6); return 0; }
";
    assert_prints("wide", source, "10 12");
}
