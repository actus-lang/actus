//! A view of a box observes the contents of the box where a view of their type
//! is taken (ADR-0147): in a binding, a result, a field and a payload. Every
//! program runs on every back end, under valgrind when it is installed.
#![cfg(unix)]

#[path = "boxed/support.rs"]
mod support;

use support::{MAIN, assert_project_runs};

/// `Leaf` owns a `Node`, whose drop contract prints its number; `Keep` and
/// `Seen` observe a `Leaf`, and `Hold` owns a box of one.
const LEAF: &str = r#"
import { open std::boxed, };

struct Node { erg id: Int, }
perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } }

struct Leaf { bytes: Array[u8, 40], count: Int, erg node: Node, }
struct Keep { abs leaf: Leaf, n: Int, }
struct Hold { erg leaf: Boxed[Leaf], n: Int, }
enum Seen { One(abs Leaf), Two { leaf: abs Leaf, n: Int, }, None, }

role Weigh { verb weigh(abs self: Self) -> Int; }
perform Weigh for Leaf { verb weigh(abs self: Leaf) -> Int { return self.count + 1000; } }

meta effect("allocation")
verb make(erg count: Int) -> Result[Boxed[Leaf], BoxedError] {
    return box(value: dat Leaf {
        bytes: Array[u8, 40](), count: count, node: Node { id: count + 1, },
    });
}

verb look(abs leaf: Leaf) -> Int { return leaf.count + (leaf.bytes[39] as Int); }
verb weight(abs any: dynamic Weigh) -> Int { return weigh(self: abs any); }
"#;

fn assert_leaf_runs(label: &str, source: &str, expected: &str) {
    let main = format!("{LEAF}{source}{MAIN}");
    assert_project_runs(label, &[("src/main.act", &main)], expected);
}

/// REQ-STD-0020
#[test]
fn a_binding_observes_the_contents_of_a_box() {
    let source = r#"
meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg first = make(count: 10)?;
    erg second = make(count: 20)?;
    {
        abs leaf: Leaf = ref first;
        println(int: leaf.count);
        println(int: look(leaf: abs leaf));
        println(int: weigh(self: abs leaf));
        println(int: weight(any: abs leaf));
        println(int: leaf.node.id);
    }
    first.count = 11;
    erg one = 1;
    { abs leaf: Leaf = ref if one == 2 { ref first } else { ref second }; println(int: leaf.count); }
    erg hold = Hold { leaf: first, n: 1, };
    { abs leaf: Leaf = ref hold.leaf; println(int: look(leaf: abs leaf)); }
    hold.leaf = make(count: 30)?;
    return Ok(0);
}
"#;
    assert_leaf_runs("binding", source, "10 10 1010 1010 11 20 11 11 31 21");
}

/// A verb that is lent a box hands back a view of the contents, its own or of
/// a box in a field, and in a payload.
///
/// REQ-STD-0020
#[test]
fn a_result_observes_the_contents_of_a_box() {
    let source = r#"
verb inside(abs leaf: Boxed[Leaf]) -> abs Leaf { return ref leaf; }
verb bare(abs leaf: Boxed[Leaf]) -> abs Leaf { return leaf; }
verb held(abs hold: Hold) -> abs Leaf { return ref hold.leaf; }
verb good(abs leaf: Boxed[Leaf]) -> Result[abs Leaf, Int] { return Ok(leaf); }
verb held_in[T](abs cell: Boxed[T]) -> abs T { return ref cell; }

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg leaf = make(count: 10)?;
    { abs seen = ref inside(leaf: abs leaf); println(int: look(leaf: abs seen)); }
    { abs seen = ref bare(leaf: abs leaf); println(int: seen.node.id); }
    { abs seen = ref held_in(cell: abs leaf); println(int: seen.count); }
    erg answer = good(leaf: abs leaf);
    println(int: case abs answer { Result.Ok(seen) => look(leaf: abs seen), Result.Err(_) => 0, });
    return Ok(0);
}
"#;
    assert_leaf_runs("result", source, "10 11 10 10 11");
    let source = r#"
verb held(abs hold: Hold) -> abs Leaf { return ref hold.leaf; }

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg hold = Hold { leaf: make(count: 10)?, n: 1, };
    { abs seen = ref held(hold: abs hold); println(int: seen.count); }
    hold.leaf.count = 12;
    return Ok(hold.n - 1);
}
"#;
    assert_leaf_runs("result-field", source, "10 11");
}

/// REQ-STD-0020
#[test]
fn a_field_and_a_payload_observe_the_contents_of_a_box() {
    let source = r#"
meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg leaf = make(count: 10)?;
    {
        erg keep = Keep { leaf: ref leaf, n: 2, };
        println(int: keep.leaf.count + keep.n);
        println(int: look(leaf: abs keep.leaf));
        erg one = Seen.One(ref leaf);
        println(int: case abs one { Seen.One(seen) => look(leaf: abs seen), _ => 0, });
        erg two = Seen.Two(leaf: ref leaf, n: 4);
        println(int: case abs two { Seen.Two(leaf: seen, n: n) => seen.count + n, _ => 0, });
        erg some: Option[abs Leaf] = Option[abs Leaf].Some(ref leaf);
        println(int: case abs some { Option.Some(seen) => seen.node.id, Option.None => 0, });
    }
    leaf.count = 15;
    println(int: leaf.count);
    return Ok(0);
}
"#;
    assert_leaf_runs("field", source, "12 10 10 14 11 15 11");
}

/// A box of a scalar, which only a C function makes, is viewed as the scalar.
///
/// REQ-STD-0020
#[test]
fn a_view_of_a_box_of_a_scalar_is_the_scalar() {
    let c = "#include <stdint.h>\n#include <stdlib.h>\n\
        int32_t *fixture_number(void) {\n\
            int32_t *block = calloc(1, 4);\n\
            *block = 7;\n\
            return block;\n\
        }\n";
    let main = r#"
import { open std::boxed, };

unsafe extern "C" verb fixture_number() -> Boxed[Int];

verb main() -> Int {
    erg number = fixture_number();
    abs seen: Int = ref number;
    println(int: seen + 1);
    return 0;
}
"#;
    let files = [("src/main.act", main), ("fixture.c", c)];
    support::assert_project_runs_with("scalar-view", &files, "fixture", "8");
}
