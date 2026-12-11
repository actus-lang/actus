//! An element of an array is the condition of an `if`, the bound of a `for`
//! and the subject of a `case` (ADR-0052).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// BUG-0279, REQ-PARSE-0005
#[test]
fn an_element_stands_before_a_block() {
    let source = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } }

verb main() -> Int {
    erg places = Array[Option[Node], 2]();
    places[1] = Option[Node].Some(Node { id: 4, bytes: Buffer[3], });
    case abs places[1] { Option.Some(node) => { println(int: node.id + 10); }, Option.None => {}, };
    for erg i in places {
        println(int: case abs places[i] { Option.Some(node) => node.id + 20, Option.None => 0, });
    }
    erg ready = Array[Bool, 2]();
    ready[1] = true;
    if ready[0] { println(int: 30); } else if ready[1] { println(int: 31); }
    if ready[1] {}
    erg counts = Array[Int, 2]();
    counts[1] = 2;
    for erg i: Int in 0..counts[1] { println(int: i + 40); }
    case counts[1] { 2 => { println(int: 50); }, _ => {}, };
    return 0;
}
"#;
    assert_prints("elements", source, "14 0 24 31 40 41 50 4");
}
