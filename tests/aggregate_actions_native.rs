//! What the actions on structs, packs, enums and arrays do when the program runs: making, reading,
//! changing, lending, observing, handing over and giving back. Each program is made by both
//! lowerings, from the syntax tree and from MIRA (ADR-0148, step M3), on every back end that is
//! built in.
#![cfg(all(unix, debug_assertions))]

#[path = "codegen/both_lowerings.rs"]
mod both_lowerings;

use both_lowerings::{assert_stops, assert_writes};

/// REQ-CG-0117, REQ-CG-0119, REQ-CG-0121
#[test]
fn a_struct_takes_part_in_every_role() {
    let source = "struct Point { erg x: Int, erg y: i64, }
struct Line { erg from: Point, erg to: Point, erg name: String, }
verb length(abs line: Line) -> Int { return line.to.x - line.from.x; }
verb first(abs line: Line) -> abs Point { return line.from; }
verb shift(ins point: Point, erg by: Int) { point.x = point.x + by; point.y += 2; }
verb raise(ins x: Int, ins y: i64) { x = x + 1; y = y * 3; }
verb grown(erg point: Point) -> Point { point.x = point.x * 2; return point; }
verb taken(dat line: Line) -> i64 { return line.to.y; }
verb main() {
    erg line = Line { from: Point { x: 1, y: 2, }, to: Point { x: 9, y: 4, }, name: \"near\", };
    println(int: length(line: abs line));
    shift(point: ins line.from, by: 5);
    println(int: first(line: abs line).x);
    raise(x: ins line.to.x, y: ins line.to.y);
    println(int: line.to.x);
    println(int: line.to.y);
    line.from = grown(point: erg line.from);
    line.name = \"far\";
    if line.to.x > 0 {
        abs seen = ref line.from;
        println(int: seen.x);
        println(int: seen.y);
    }
    println(string: line.name);
    println(int: taken(line: dat line));
}
";
    assert_writes(source, "8\n6\n10\n12\n12\n4\nfar\n12\n");
}

/// REQ-CG-0076, REQ-CG-0119
#[test]
fn the_numbers_of_a_pack_are_read_changed_and_lent() {
    let pack = |name: &str, layout: &str| {
        format!(
            "pack {name} {{ erg storage: u64; layout {layout}; fields {{ erg a: u3 at 0;
    erg b: i5 at 3; erg c: u16 at 8; erg d: Array[u8, 2] at 24; erg e: Array[u4, 6] at 40; }} }}
"
        )
    };
    let actions = "struct Held { erg key: u8, erg low: Low, erg high: High, }
verb raise(ins number: u16) { number = number + 1; }
verb fill(ins bytes: Array[u8, 2]) { bytes[0] = 200; bytes[1] = bytes[1] + 1; }
verb count(ins fours: Array[u4, 6]) { for erg i in 0..6 { fours[i] = (i as u4) + 3; } }
verb sum(abs fours: Array[u4, 6]) -> Int {
    erg sum = 0;
    for erg i in 0..6 { sum = sum + (fours[i] as Int); }
    return sum;
}
verb main() {
    erg held = Held { key: 1, low: Low { storage: 0, }, high: High { storage: 0, }, };
    held.low.a = 5;
    held.low.b = -7;
    held.low.c = 999;
    held.low.d[1] = 9;
    held.high.b = -16;
    held.high.c = 65000;
    raise(number: ins held.low.c);
    raise(number: ins held.high.c);
    fill(bytes: ins held.low.d);
    println(int: held.low.storage);
    count(fours: ins held.low.e);
    count(fours: ins held.high.e);
    println(int: sum(fours: abs held.low.e) + sum(fours: abs held.high.e));
    held.high.d = held.low.d;
    println(int: held.high.d[0]);
    println(int: held.high.d[1]);
    println(int: held.high.c);
    println(int: held.high.b);
    println(int: held.low.b);
    println(int: held.key);
}
";
    let source = pack("Low", "little") + &pack("High", "big") + actions;
    assert_writes(&source, "46305372365\n66\n200\n10\n65001\n-16\n-7\n1\n");
}

/// REQ-CG-0032, REQ-CG-0117
#[test]
fn an_enum_has_the_payload_of_its_variant() {
    let source = "struct Point { erg x: Int, erg y: i64, }
enum Shape { Nothing, One(Int), Two(Point, Int), Row(Array[Int, 3]), }
enum Side { Left, Right, }
verb show(abs shape: Shape) {
    case shape {
        Shape.Nothing => { println(int: 0); },
        Shape.One(number) => { println(int: number); },
        Shape.Two(point, number) => { println(int: point.x + number); println(int: point.y); },
        Shape.Row(row) => { println(int: row[0] + row[1] + row[2]); },
    };
}
verb other(abs side: Side) -> Side {
    return case side { Side.Left => Side.Right, Side.Right => Side.Left, };
}
verb main() {
    erg shape = Shape.Two(Point { x: 6, y: 7, }, 8);
    show(shape: abs shape);
    shape = Shape.One(4);
    show(shape: abs shape);
    erg row = Array[Int, 3]();
    row[2] = 3;
    row[0] = 20;
    shape = Shape.Row(row);
    show(shape: abs shape);
    shape = Shape.Nothing;
    show(shape: abs shape);
    erg side = Side.Left;
    side = other(side: abs side);
    println(bool: side == Side.Right);
}
";
    assert_writes(source, "14\n7\n4\n23\n0\ntrue\n");
}

/// REQ-CG-0117, REQ-CG-0118
#[test]
fn an_option_holds_a_view_and_a_result_goes_on() {
    let source = "struct Point { erg x: Int, erg y: i64, }
enum Fault { Odd, }
verb find(abs row: Array[Point, 3], erg x: Int) -> Option[abs Point] {
    for erg i in 0..3 { if row[i].x == x { return Option[abs Point].Some(row[i]); } }
    return Option[abs Point].None;
}
verb half(erg number: Int) -> Result[Int, Fault] {
    if number % 2 == 1 { return Result[Int, Fault].Err(Fault.Odd); }
    return Result[Int, Fault].Ok(number / 2);
}
verb quarter(erg number: Int) -> Result[Point, Fault] {
    erg first = half(number: number)?;
    erg x = half(number: first)?;
    return Result[Point, Fault].Ok(Point { x: x, y: 1, });
}
verb main() {
    erg row = Array[Point, 3]();
    row[1] = Point { x: 4, y: 44, };
    for erg x in 4..6 {
        erg found = find(row: abs row, x: x);
        case found {
            Option.Some(point) => { println(int: point.y); },
            Option.None => { println(int: -1); },
        };
    }
    for erg number in 6..9 {
        erg made = quarter(number: number);
        case made {
            Result.Ok(point) => { println(int: point.x); },
            Result.Err(fault) => { println(string: \"odd\"); },
        };
    }
}
";
    assert_writes(source, "44\n-1\nodd\nodd\n2\n");
}

/// REQ-CG-0003, REQ-CG-0117
#[test]
fn an_element_is_the_one_that_the_index_names() {
    let source = "struct Point { erg x: Int, erg y: i64, }
verb raise(ins number: Int) { number = number + 1; }
verb main() {
    erg row = Array[Point, 3]();
    for erg i in 0..3 { row[i] = Point { x: i * 10, y: 9, }; raise(number: ins row[i].x); }
    println(int: row[0].x);
    println(int: row[2].x);
    erg table = Array[Array[u8, 2], 2]();
    table[1][0] = 7;
    table[0] = copy(value: abs table[1]);
    println(int: table[0][0]);
    println(int: table[1][1]);
}
";
    assert_writes(source, "1\n21\n7\n0\n");
    let actions = "erg row = Array[Int, 3](); erg at = 3; row[at] = 1;";
    assert_stops(actions, "index out of bounds", "row[at]");
}

/// REQ-CG-0121
#[test]
fn a_value_is_made_of_the_parts_of_the_one_that_it_replaces() {
    let source = "struct Point { erg x: Int, erg y: i64, }
struct Line { erg from: Point, erg to: Point, }
verb turned(abs line: Line) -> Line {
    return Line { from: Point { x: line.to.x, y: line.to.y, }, to: Point { x: line.from.x, y: 0, }, };
}
verb main() {
    erg line = Line { from: Point { x: 1, y: 2, }, to: Point { x: 3, y: 4, }, };
    line = Line { from: line.to, to: line.from, };
    println(int: line.from.x);
    println(int: line.to.y);
    line = turned(line: abs line);
    println(int: line.from.x);
    println(int: line.to.x);
}
";
    assert_writes(source, "3\n2\n1\n3\n");
}

/// REQ-CG-0122
#[test]
fn a_large_value_goes_through_calls_ways_and_turns() {
    let source = "struct Large { erg row: Array[i64, 9000], erg tag: Int, }
struct Both { erg one: Large, erg two: Large, }
verb made(erg tag: Int) -> Large {
    erg large = Large { row: Array[i64, 9000](), tag: tag, };
    large.row[3] = 7;
    return large;
}
verb next(abs before: Large) -> Large {
    erg large = Large { row: Array[i64, 9000](), tag: before.tag + 1, };
    large.row[8999] = before.row[3] + 1;
    return large;
}
verb change(ins large: Large) { large.tag = large.tag + 100; }
verb taken(dat large: Large) -> Int { return large.tag; }
verb chosen(erg first: Bool, dat one: Large, dat two: Large) -> Large {
    if first { return one; }
    return two;
}
verb main() {
    erg large = made(tag: 1);
    large = next(before: abs large);
    println(int: large.tag);
    println(int: large.row[8999]);
    for erg turn in 0..3 {
        erg other = made(tag: turn * 10);
        if turn == 1 { large = other; } else { println(int: taken(large: dat other)); }
        large = next(before: abs large);
    }
    println(int: large.tag);
    erg both = Both { one: made(tag: 4), two: large, };
    change(large: ins both.two);
    println(int: both.one.tag + both.two.tag);
    both.one = next(before: abs both.two);
    println(int: both.one.tag);
    erg last = chosen(first: false, one: made(tag: 8), two: made(tag: 9));
    println(int: last.tag);
}
";
    assert_writes(source, "2\n8\n0\n20\n12\n116\n113\n9\n");
}

/// REQ-CG-0123
#[test]
fn a_new_array_is_zero_in_every_turn() {
    let source = "verb main() {
    for erg turn in 0..3 {
        erg row = Array[i64, 40]();
        println(int: row[turn + 1]);
        for erg i in 0..40 { row[i] = 5; }
    }
}
";
    assert_writes(source, "0\n0\n0\n");
}

/// REQ-CG-0119
#[test]
fn a_part_between_two_bytes_is_lent() {
    let source = "meta repr(C)
struct Point { x: Int, y: i64, }
meta repr(packed)
struct Packed { key: u8, point: Point, last: i64, row: Array[i64, 2], }
verb raise(ins number: i64) { number = number + 1; }
verb shift(ins point: Point) { point.x = point.x + 1; point.y = point.y + 2; }
verb sum(abs point: Point) -> i64 { return point.y + (point.x as i64); }
verb main() {
    erg packed = Packed { key: 1, point: Point { x: 2, y: 3, }, last: 4, row: Array[i64, 2](), };
    packed.row[1] = 6;
    raise(number: ins packed.last);
    raise(number: ins packed.row[1]);
    raise(number: ins packed.point.y);
    shift(point: ins packed.point);
    println(int: packed.last);
    println(int: packed.row[1]);
    println(int: sum(point: abs packed.point));
    println(int: packed.key);
}
";
    assert_writes(source, "5\n7\n9\n1\n");
}
