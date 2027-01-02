//! Dynamic objects when the program runs: what a method of one gets and gives back, and which
//! participants can be one. Each program is made by both lowerings, from the syntax tree and from
//! MIRA (ADR-0148, step M3), on every back end that is built in.
#![cfg(all(unix, debug_assertions))]

#[path = "codegen/both_lowerings.rs"]
mod both_lowerings;

use both_lowerings::{BACKENDS, LOWERINGS, assert_writes, run};

const SIZED: &str = "role Sized { verb size(abs self: Self) -> Int; }
verb seen(abs value: dynamic Sized) -> Int { return size(self: abs value); }
";

fn assert_sizes(source: &str, expected: &str) {
    assert_writes(&format!("{SIZED}{source}"), expected);
}

/// REQ-CG-0012, REQ-CG-0122
#[test]
fn a_dynamic_method_takes_and_gives_participants_of_every_kind() {
    let source = "struct Page { erg size: Int, }
struct Big { erg a: i128, erg b: Int, }
role Desk {
    verb big(abs self: Self, erg n: Int, ins t: Int, dat p: Page, abs q: Page) -> Big;
    verb name(abs self: Self) -> String;
    verb shown(abs self: Self);
    verb page(abs self: Self) -> abs Page;
}
perform Desk for Page {
    verb big(abs self: Page, erg n: Int, ins t: Int, dat p: Page, abs q: Page) -> Big {
        t += 1;
        return Big { a: 2i128, b: self.size + n + p.size + q.size, };
    }
    verb name(abs self: Page) -> String { return \"page\"; }
    verb shown(abs self: Page) { println(int: self.size); }
    verb page(abs self: Page) -> abs Page { return self; }
}
verb used(abs desk: dynamic Desk) -> Int {
    erg t = 1;
    erg q = Page { size: 100, };
    erg b = big(self: abs desk, n: 10, t: ins t, p: dat Page { size: 1000, }, q: abs q);
    shown(self: abs desk);
    println(string: name(self: abs desk));
    println(int: b.b);
    println(int: page(self: abs desk).size);
    return t + b.a as Int;
}
verb main() { erg p = Page { size: 4, }; println(int: used(desk: abs p)); }
";
    assert_writes(source, "4\npage\n1114\n4\n4\n");
}

/// REQ-CG-0012, REQ-CG-0119
#[test]
fn an_object_is_made_of_a_word_an_element_and_a_part_that_is_not_aligned() {
    let source = "enum Side { Left, Right, }
meta repr(C)
struct Page { size: Int, }
meta repr(packed)
struct Header { kind: u8, page: Page, }
perform Sized for Side {
    verb size(abs self: Side) -> Int { return case self { Side.Left => 1, Side.Right => 2, }; }
}
perform Sized for Page { verb size(abs self: Page) -> Int { return self.size; } }
verb main() {
    erg side = Side.Right;
    println(int: seen(value: abs side));
    println(int: seen(value: abs Side.Left));
    erg header = Header { kind: 1u8, page: Page { size: 8, }, };
    println(int: seen(value: abs header.page));
    erg pages = Array[Page, 2]();
    pages[1].size = 3;
    println(int: seen(value: abs pages[1]));
    println(int: seen(value: abs Page { size: 6, }));
}
";
    assert_sizes(source, "2\n1\n8\n3\n6\n");
}

/// REQ-CG-0012
#[test]
fn a_value_of_a_type_of_the_language_is_a_dynamic_object() {
    let source = "perform Sized for Buffer {
    verb size(abs self: Buffer) -> Int { return buffer_length(buffer: abs self); }
}
perform Sized for Array[u8, 3] { verb size(abs self: Array[u8, 3]) -> Int { return self[1] as Int; } }
perform Sized for Option[Int] {
    verb size(abs self: Option[Int]) -> Int { return case self { Option.Some(n) => n, Option.None => 0, }; }
}
verb main() {
    erg bytes = Buffer[7];
    println(int: seen(value: abs bytes));
    erg row = Array[u8, 3]();
    row[1] = 9u8;
    println(int: seen(value: abs row));
    erg some = Option[Int].Some(5);
    println(int: seen(value: abs some));
}
";
    assert_sizes(source, "7\n9\n5\n");
}

/// The object is lent the participant itself, so a check of the method sees what it holds now.
/// REQ-CG-0012
#[test]
fn a_check_inside_a_dynamic_method_stops_the_program() {
    let source = "struct Row { erg cells: Array[Int, 2], at: Int, }
perform Sized for Row { verb size(abs self: Row) -> Int { return self.cells[self.at]; } }
verb main() {
    erg row = Row { cells: Array[Int, 2](), at: 1, };
    row.cells[1] = 4;
    println(int: seen(value: abs row));
    row.at = 2;
    println(int: seen(value: abs row));
}
";
    for backend in BACKENDS {
        for lowering in LOWERINGS {
            let done = run(&format!("{SIZED}{source}"), backend, lowering);
            assert_eq!((done.stdout.as_str(), done.exit), ("4\n", Some(101)), "{backend}");
            assert!(done.stderr.starts_with("error: index out of bounds at "), "{}", done.stderr);
        }
    }
}
