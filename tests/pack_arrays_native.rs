//! Array fields of a pack: the elements are bits of the storage, whatever their width, and what an
//! action does with one of them leaves every other bit as it was (ADR-0042). The programs run on
//! every back end that is built in, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_stops};

/// The bits of a pack, bit 0 the lowest: `layout big` has them in the last byte of the storage.
struct Bits {
    bits: Vec<bool>,
    big: bool,
}

impl Bits {
    fn new(bytes: &[u8], big: bool) -> Self {
        let mut bytes = bytes.to_vec();
        if big {
            bytes.reverse();
        }
        let bits = bytes.iter().flat_map(|byte| (0..8).map(move |bit| byte >> bit & 1 == 1));
        Self { bits: bits.collect(), big }
    }

    fn bytes(&self) -> Vec<u8> {
        let byte = |bits: &[bool]| {
            bits.iter().enumerate().fold(0, |byte, (bit, on)| byte | u8::from(*on) << bit)
        };
        let mut bytes = self.bits.chunks(8).map(byte).collect::<Vec<u8>>();
        if self.big {
            bytes.reverse();
        }
        bytes
    }

    /// Writes the low bits of `value` into element `index` of three that begin at bit `first`.
    fn write(&mut self, (first, width): (usize, usize), index: usize, value: u128) {
        let place = if self.big { 2 - index } else { index };
        for bit in 0..width {
            self.bits[first + place * width + bit] = value >> bit & 1 == 1;
        }
    }
}

fn joined(bytes: &[u8]) -> String {
    bytes.iter().map(u8::to_string).collect::<Vec<_>>().join(" ")
}

/// A program with a pack of three numbers of `width` bits between two other fields. It writes
/// element 1 by a computed index, element 0 by a constant one, changes element 2, and prints the
/// bytes of the storage after it, with what it should print.
fn neighbours(width: usize, layout: &str) -> (String, String) {
    let first = 3;
    let size = (first + 3 * width) / 8 + 1;
    let tail = size * 8 - first - 3 * width;
    let bytes = (0..size).map(|byte| (byte * 37 + 90) as u8).collect::<Vec<_>>();
    let mut bits = Bits::new(&bytes, layout == "big");
    let most = u128::MAX >> (128 - width);
    let (one, two) = (most / 3 * 2 + 1, most / 5);
    bits.write((first, width), 1, one);
    bits.write((first, width), 0, two);
    bits.write((first, width), 2, most);
    let set = bytes.iter().enumerate().map(|(at, byte)| format!("p.storage[{at}] = {byte};"));
    let source = format!(
        "pack Q {{ erg storage: Array[u8, {size}]; layout {layout}; fields {{
    erg head: u{first} at 0; erg part: Array[u{width}, 3] at {first}; erg tail: u{tail} at {};
}} }}
verb at(erg i: Int) -> Int {{ return i; }}
verb main() -> Int {{
    erg p = Q {{ storage: Array[u8, {size}](), }};
    {}
    erg head = p.head; erg tail = p.tail;
    p.part[at(i: 1)] = {one};
    p.part[0] = {two};
    p.part[at(i: 2)] |= {most};
    if p.head != head || p.tail != tail || p.part[at(i: 1)] != {one} {{ return 1; }}
    if p.part[at(i: 0)] != {two} || p.part[2] != {most} {{ return 2; }}
    for erg i in 0..{size} {{ println(int: p.storage[i] as Int); }}
    return 0;
}}
",
        first + 3 * width,
        set.collect::<Vec<_>>().join(" "),
    );
    (source, joined(&bits.bytes()))
}

/// An element of every width is read, written and changed by a constant and a computed index, and
/// no bit beside it changes, in both layouts.
///
/// GitHub issue #344.
/// REQ-CG-0075
#[test]
fn a_write_of_an_element_changes_its_own_bits_alone() {
    for width in [1, 3, 5, 7, 8, 12, 16, 17, 31, 32, 57, 64, 65, 127, 128] {
        for layout in ["little", "big"] {
            let (source, expected) = neighbours(width, layout);
            assert_prints(&format!("pack-element-u{width}-{layout}"), &source, &expected);
        }
    }
}

/// The elements of a pack whose storage is one integer are its bits, a signed one keeps its sign,
/// and a number that the element does not hold stops the program before a bit changes.
///
/// GitHub issue #344.
/// REQ-CG-0070, REQ-CG-0075
#[test]
fn an_element_is_a_number_of_its_declared_type() {
    let program = |channel: &str, change: &str| {
        format!(
            "pack Levels {{ erg storage: u16; layout little; fields {{
    erg level: Array[u3, 3] at 0; erg trim: Array[i2, 3] at 9; erg on: u1 at 15;
}} }}
verb raise(ins levels: Levels, erg channel: Int, erg by: u3) {{ levels.level[channel] += by; }}
verb main() -> Int {{
    erg levels = Levels {{ storage: 32768, }};
    levels.trim[1] = -2;
    raise(levels: ins levels, channel: 2, by: 6);
    println(int: levels.storage as Int); println(int: levels.trim[1] as Int);
    raise(levels: ins levels, channel: {channel}, by: {change});
    println(int: levels.storage as Int);
    return 0;
}}
"
        )
    };
    assert_prints("pack-levels", &program("2", "1"), "37248 -2 37312");
    let outside = "index out of bounds";
    for (channel, change, message) in
        [("2", "2", "integer overflow"), ("3", "1", outside), ("-1", "1", outside)]
    {
        assert_stops("pack-levels", &program(channel, change), ("37248 -2", message));
    }
}

/// A verb takes the whole field as `abs` and `ins`, a copy is an array of its own, a loop goes over
/// the elements, and an array is assigned to the field.
///
/// GitHub issue #344.
/// REQ-CG-0076
#[test]
fn an_array_field_takes_part_in_an_action_as_an_array() {
    for layout in ["little", "big"] {
        let source = format!(
            "pack Q {{ erg storage: Array[u8, 3]; layout {layout}; fields {{
    erg low: u4 at 0; erg part: Array[u5, 3] at 4; erg high: u5 at 19;
}} }}
struct Holder {{ q: Q, }}
verb sum(abs part: Array[u5, 3]) -> Int {{
    return (part[0] as Int) * 10000 + (part[1] as Int) * 100 + part[2] as Int;
}}
verb turn(ins part: Array[u5, 3], erg by: u5) {{ for erg i in 0..3 {{ part[i] ^= by; }} }}
verb show(abs q: Q) {{ for erg i in 0..3 {{ println(int: q.storage[i] as Int); }} }}
verb main() -> Int {{
    erg holder = Holder {{ q: Q {{ storage: Array[u8, 3](), }}, }};
    holder.q.low = 10; holder.q.high = 17;
    erg part = Array[u5, 3](); part[0] = 9; part[1] = 20; part[2] = 31;
    holder.q.part = part;
    println(int: sum(part: abs holder.q.part));
    erg before = copy(value: abs holder.q.part);
    turn(part: ins holder.q.part, by: 31);
    println(int: sum(part: abs holder.q.part)); println(int: sum(part: abs before));
    for erg i in holder.q.part {{ println(int: holder.q.part[i] as Int); }}
    println(int: holder.q.low as Int); println(int: holder.q.high as Int);
    show(q: abs holder.q);
    return 0;
}}
"
        );
        let mut bits = Bits::new(&[0, 0, 0], layout == "big");
        for bit in [1, 3, 19, 23] {
            bits.bits[bit] = true;
        }
        for (index, value) in [22, 11, 0].into_iter().enumerate() {
            bits.write((4, 5), index, value);
        }
        let expected = format!("92031 221100 92031 22 11 0 10 17 {}", joined(&bits.bytes()));
        assert_prints(&format!("pack-whole-{layout}"), &source, &expected);
    }
}

/// A view of a field whose elements lie as an array does is the place in the storage. A view of
/// elements that are bits has no such place, so the program is rejected and gets no address of a
/// copy.
///
/// GitHub issue #344.
/// REQ-CG-0076, REQ-VIEW-0120
#[test]
fn a_kept_view_of_an_array_field_is_never_a_copy() {
    let program = |width: u32| {
        format!(
            "struct Seen {{ abs part: Array[u{width}, 2], }}
pack Q {{ erg storage: Array[u8, 16]; layout little; fields {{
    erg part: Array[u{width}, 2] at 0; erg rest: u64 at {}; erg last: u{} at {};
}} }}
verb see(abs q: Q) -> Seen {{ return Seen {{ part: q.part, }}; }}
verb main() -> Int {{
    erg q = Q {{ storage: Array[u8, 16](), }};
    q.part[1] = 6;
    erg seen = see(q: abs q);
    println(int: seen.part[1] as Int);
    return 0;
}}
",
            2 * width,
            64 - 2 * width,
            2 * width + 64,
        )
    };
    assert_prints("pack-view", &program(16), "6");
    cli_objects::on_every_backend(|backend| {
        let refused = cli_objects::object_of("pack-view-of-bits", backend, &program(31));
        let message = refused.expect_err("the build keeps a view of bits");
        assert!(message.contains("error[E1174]"), "{backend}: {message}");
        assert!(message.contains("are bits of the pack `Q`"), "{backend}: {message}");
    });
}

/// What only acts on the field for as long as it runs keeps no view of it, also when the elements
/// are bits: a call that observes it as `ref`, as a part of a pack that an arm observes, or beside
/// a result that holds no view; and a statement that only names it.
///
/// GitHub issue #344.
/// REQ-CG-0076, REQ-VIEW-0120
#[test]
fn an_action_that_keeps_no_view_takes_a_field_of_bits() {
    let kinds =
        [("u31", "little", 32), ("u32", "little", 32), ("u32", "big", 32), ("u8", "little", 5)];
    for (number, layout, first) in kinds {
        let width: u32 = number[1..].parse().expect("a width");
        let end = first + 2 * width;
        let source = format!(
            "pack Q {{ erg storage: Array[u8, 16]; layout {layout}; fields {{
    erg low: u{first} at 0; erg part: Array[{number}, 2] at {first};
    erg rest: u{} at {end};
}} }}
verb sum(abs part: Array[{number}, 2]) -> Int {{ return (part[0] as Int) * 10 + part[1] as Int; }}
verb look(abs q: Q) {{
    println(int: sum(part: ref q.part)); println(int: sum(part: abs (q.part)));
    q.part; ref q.part;
    if q.part[0] == 5 {{ q.part; }} else {{ q.part; }}
    erg seen = Option[abs Q].Some(q);
    case abs seen {{
        Option.Some(found) => {{ println(int: sum(part: abs found.part)); }},
        Option.None => {{ }},
    }};
}}
verb main() -> Int {{
    erg q = Q {{ storage: Array[u8, 16](), }};
    q.part[0] = 5; q.part[1] = 6;
    look(q: abs q);
    return 0;
}}
",
            128 - end,
        );
        assert_prints(&format!("pack-observed-{number}-{layout}"), &source, "56 56 56");
    }
}

/// A field that ends at the last bit of the storage is read and written inside the storage: a
/// pack at the end of a heap block changes nothing behind it. A field of 63 bits is built too.
///
/// GitHub issue #344.
/// REQ-CG-0075
#[test]
fn an_access_of_a_field_stays_inside_the_storage() {
    let source = r#"import { open std::boxed, };
pack Q { erg storage: u32; layout little; fields { erg low: u15 at 0; erg high: u17 at 15; } }
pack Wide { erg storage: u64; layout big; fields { erg low: u63 at 0; erg high: u1 at 63; } }
struct Held { q: Q, }
meta effect("allocation")
verb act() -> Result[Int, BoxedError] {
    erg held = box(value: dat Held { q: Q { storage: 0, }, })?;
    held.q.high = 70000;
    println(int: held.q.low as Int);
    return Result[Int, BoxedError].Ok(held.q.high as Int);
}
meta effect("allocation")
verb main() -> Int {
    erg result = act();
    case dat result { Result.Ok(high) => { println(int: high); }, Result.Err(_) => { return 1; }, };
    erg wide = Wide { storage: 0, };
    wide.low = 9223372036854775807;
    println(int: wide.high as Int); println(int: (wide.low >> 62) as Int);
    return 0;
}
"#;
    checked_runs::assert_project_prints(
        "pack-in-a-block",
        &[("src/main.act", source)],
        "0 70000 0 1",
    );
}

/// The storage of a pack is read through its name, through a field that observes it and through a
/// call that lends it.
/// REQ-CG-0075, REQ-CG-0085
#[test]
fn the_storage_is_read_through_what_lends_the_pack() {
    let source = r#"
pack Q { erg storage: u32; layout little; fields { erg low: u16 at 0; erg high: u16 at 16; } }
struct Shown { abs q: Q, }
verb lent(abs q: Q) -> abs Q { return q; }
verb tried(abs q: Q) -> Result[abs Q, Int] { return Result[abs Q, Int].Ok(q); }
verb read(abs q: Q) -> Result[Int, Int] {
    erg shown = Shown { q: q, };
    println(int: q.storage as Int); println(int: shown.q.storage as Int);
    println(int: lent(q: abs q).storage as Int);
    return Result[Int, Int].Ok(tried(q: abs q)?.storage as Int);
}
verb main() -> Int {
    erg q = Q { storage: 0x00020005u32, };
    erg found = read(q: abs q);
    case found { Result.Ok(n) => { println(int: n); }, Result.Err(_) => { return 1; }, };
    return 0;
}
"#;
    assert_prints("pack-storage-lent", source, "131077 131077 131077 131077");
}
