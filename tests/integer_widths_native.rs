//! Numbers of every width: what a cast, a shift and an index check before they
//! act, and that the check is made in a type that holds both numbers (ADR-0042,
//! ADR-0044). The programs run on every back end that is built in, under
//! valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_stops};

const OUT_OF_RANGE: &str = "integer value out of range";

/// A number below the smallest one of the target stops the program as one above the largest does,
/// and the bounds themselves are numbers of the target.
///
/// GitHub issue #270.
/// REQ-CG-0067
#[test]
fn a_cast_stops_for_a_number_that_the_target_does_not_hold() {
    for (source, target, outside, smallest, largest) in [
        ("i16", "i8", "-200i16", "-128", "127"),
        ("i16", "i8", "-129i16", "-128", "127"),
        ("Int", "i3", "-5", "-4", "3"),
        ("Int", "u8", "-1", "0", "255"),
        ("i64", "i33", "-4294967297i64", "-4294967296", "4294967295"),
        ("u64", "i64", "9223372036854775808u64", "0", "9223372036854775807"),
        ("u64", "u63", "9223372036854775808u64", "0", "9223372036854775807"),
        ("i64", "u63", "-1i64", "0", "9223372036854775807"),
        ("u8", "u7", "128u8", "0", "127"),
    ] {
        let program = |third: &str| {
            format!(
                "verb to(erg n: {source}) -> {target} {{ return n as {target}; }}
verb main() -> Int {{
    if to(n: {smallest}) == {smallest} {{ println(int: 1); }}
    if to(n: {largest}) == {largest} {{ println(int: 2); }}
    if to(n: {third}) == 0 {{ println(int: 3); }}
    return 0;
}}
"
            )
        };
        let label = format!("cast-{source}-{target}");
        assert_prints(&label, &program("0"), "1 2 3");
        assert_stops(&label, &program(outside), ("1 2", OUT_OF_RANGE));
    }
}

/// A number of a width that no machine integer has is a number of that width after the cast: it is
/// computed with, handed over, and written beside other elements and fields.
///
/// GitHub issue #271.
/// REQ-CG-0067
#[test]
fn a_cast_gives_a_number_of_the_width_of_its_type() {
    let source = "
struct Pair { small: u4, next: u8, }
verb make(erg a: Int) -> Option[u4] { return Option[u4].Some(a as u4); }
verb main() -> Int {
    erg n = 5;
    erg cells = Array[u7, 3]();
    cells[0] = 1; cells[2] = 3;
    cells[1] = n as u7;
    println(int: cells[0] as Int * 100 + cells[1] as Int * 10 + cells[2] as Int);
    erg pair = Pair { small: n as u4, next: 200, };
    println(int: pair.small as Int + pair.next as Int);
    erg o = make(a: 9);
    case dat o { Option.Some(v) => { erg x = v; x +%= v; println(int: x as Int); }, Option.None => { }, };
    return 0;
}
";
    assert_prints("cast-widths", source, "153 205 2");
}

/// The count of a shift is an unsigned number of its own type, also where its highest bit is set
/// or the width of the value is no number of that type.
///
/// GitHub issue #272.
/// REQ-CG-0060
#[test]
fn a_count_that_is_narrower_than_the_value_keeps_its_number() {
    let source = "
verb left(erg k: Int, erg n: u4) -> Int { return k << n; }
verb byte(erg k: u8, erg n: u3) -> u8 { return k << n; }
verb right(erg k: i64, erg n: u6) -> i64 { return k >> n; }
verb main() -> Int {
    println(int: left(k: 1, n: 7)); println(int: left(k: 1, n: 8)); println(int: left(k: 1, n: 15));
    println(int: byte(k: 1, n: 4) as Int); println(int: byte(k: 1, n: 7) as Int);
    println(int: right(k: -9223372036854775807i64, n: 63) as Int);
    return 0;
}
";
    assert_prints("narrow-counts", source, "128 256 32768 16 128 -1");
    let stops = "
verb byte(erg k: u8, erg n: u16) -> u8 { return k << n; }
verb main() -> Int { println(int: byte(k: 1, n: 7) as Int); println(int: byte(k: 1, n: 256) as Int); return 0; }
";
    assert_stops("wide-count", stops, ("128", "shift count out of range"));
}

/// An index is compared with the capacity in a type that holds both: the capacity is no number of
/// a small index type, and a negative index is out of bounds.
///
/// GitHub issue #273.
/// REQ-CG-0068
#[test]
fn an_index_of_a_small_type_is_compared_with_the_whole_capacity() {
    let program = |index: &str, last: &str| {
        format!(
            "verb at(abs cells: Array[u8, 300], erg i: {index}) -> Int {{ return cells[i] as Int; }}
verb main() -> Int {{
    erg cells = Array[u8, 300]();
    cells[0] = 7; cells[44] = 9; cells[100] = 11; cells[255] = 13;
    println(int: at(cells: abs cells, i: 0)); println(int: at(cells: abs cells, i: 44));
    println(int: at(cells: abs cells, i: 100)); println(int: at(cells: abs cells, i: {last}));
    return 0;
}}
"
        )
    };
    for index in ["u8", "u32", "Usize", "Int"] {
        assert_prints(&format!("index-{index}"), &program(index, "255"), "7 9 11 13");
    }
    for (index, last) in [("i8", "-1"), ("Int", "-1"), ("Int", "300"), ("u16", "300")] {
        let label = format!("index-{index}-outside");
        assert_stops(&label, &program(index, last), ("7 9 11", "index out of bounds"));
    }
    let whole = "
verb main() -> Int {
    erg cells = Array[u8, 256]();
    erg i: u8 = 200;
    cells[i] = 5;
    println(int: cells[i] as Int + cells[200] as Int);
    return 0;
}
";
    assert_prints("index-256", whole, "10");
}

const FIELDS: &str = "
pack Bits { erg storage: u16; layout little; fields { erg small: u3 at 0; erg signed: i5 at 3; erg rest: u8 at 8; } }
";

/// A field of a pack is a number of its declared width when it is read, written and computed with,
/// and a number that does not fit leaves the bits beside it as they are.
///
/// GitHub issue #269.
/// REQ-CG-0070
#[test]
fn a_pack_field_is_a_number_of_its_own_width() {
    let program = |act: &str| {
        format!(
            "{FIELDS}verb main() -> Int {{
    erg bits = Bits {{ storage: 0, }};
    erg nine = 9;
    bits.rest = 255;
    bits.small = 5;
    bits.signed = -16;
    println(int: bits.small as Int + bits.signed as Int);
    {act}
    println(int: bits.small); println(int: bits.signed); println(int: bits.rest);
    return 0;
}}
"
        )
    };
    for (label, act, output) in [
        ("wrapping", "bits.small +%= 4;", "-11 1 -16 255"),
        ("saturating", "bits.small +|= 4;", "-11 7 -16 255"),
        ("signed", "bits.signed += 15;", "-11 5 -1 255"),
        ("largest", "bits.small += 2;", "-11 7 -16 255"),
    ] {
        assert_prints(&format!("pack-width-{label}"), &program(act), output);
    }
    let overflow = "integer overflow";
    for (label, act, message) in [
        ("write", "bits.small = nine as u3;", OUT_OF_RANGE),
        ("write-signed", "bits.signed = (0 - nine - 8) as i5;", OUT_OF_RANGE),
        ("sum", "bits.small += 4;", overflow),
        ("operands", "bits.rest = (bits.small + bits.small) as u8;", overflow),
        ("difference", "bits.signed -= 1;", overflow),
    ] {
        assert_stops(&format!("pack-width-{label}"), &program(act), ("-11", message));
    }
}

/// A conditional whose arms are literals, or a literal beside a value of the type of the field,
/// gives a pack the number of the arm that is taken.
///
/// GitHub issue #269.
/// REQ-TYPE-0076, REQ-TYPE-0056
#[test]
fn a_pack_takes_the_number_of_the_arm_that_is_taken() {
    let source = format!(
        "{FIELDS}pack Byte {{ erg storage: u8; layout little; fields {{ erg low: u8 at 0; }} }}
verb show(erg k: Int) -> Int {{
    erg u = 200u8;
    erg bits = Bits {{ storage: 0, }};
    bits.rest = if k == 0 {{ u }} else {{ 2 }};
    bits.small = case k {{ 0 => 7, 1 => {{ 5; }}, _ => 1, }};
    bits.signed = if k == 0 {{ -16 }} else if k == 1 {{ 15 }} else {{ return 9; }};
    erg byte = Byte {{ storage: if k == 0 {{ 3 }} else {{ u }}, }};
    println(int: bits.rest); println(int: bits.small); println(int: bits.signed); println(int: byte.low);
    return 0;
}}
verb main() -> Int {{ println(int: show(k: 0) + show(k: 1) + show(k: 2)); return 0; }}
"
    );
    assert_prints("pack-conditionals", &source, "200 7 -16 3 2 5 15 200 9");
}
