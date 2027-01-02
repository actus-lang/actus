//! What a buffer holds before the program writes into it, and the numbers that measure one.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// Every byte of a new buffer is zero, whatever the storage that it takes held before.
///
/// REQ-TYPE-0050
#[test]
fn a_new_buffer_holds_zeros() {
    let source = "
verb sum(abs bytes: Buffer, erg n: Int) -> Int {
    erg total = 0;
    for erg i in 0..n { total += bytes[i] as Int; }
    return total;
}
verb turn(erg n: Int) -> Int {
    erg bytes = Buffer[n];
    erg before = sum(bytes: abs bytes, n: n);
    for erg i in 0..n { bytes[i] = 255u8; }
    return before + sum(bytes: abs bytes, n: n);
}
verb main() -> Int {
    for erg i in 0..4 { println(int: turn(n: 16)); }
    println(int: turn(n: 3000));
    println(int: turn(n: 3000));
    return 0;
}
";
    assert_prints("zeros", source, "4080 4080 4080 4080 765000 765000");
}

/// The length of a `Buffer` holds an arm that leaves with `Ok`, a call of a role method and a
/// constant.
///
/// GitHub issue #320.
/// REQ-CG-0072
#[test]
fn the_length_of_a_buffer_is_an_expression_like_any_other() {
    let source = "
const SIZE: Int = 4;
role Sized { verb size(abs self: Self) -> Int; }
struct Shelf { erg places: Int, }
perform Sized for Shelf { verb size(abs self: Shelf) -> Int { return self.places; } }
verb twice(erg n: Int) -> Int { return n * 2; }
verb held(abs bytes: Buffer) -> Int { return buffer_length(buffer: abs bytes) as Int; }
verb chosen(erg k: Int) -> Result[Int, Int] {
    erg bytes = Buffer[2 + case k { 1 => 1, 2 => { return Err(5); }, _ => { return Ok(99); }, }];
    return Ok(held(bytes: abs bytes));
}
verb shown(erg k: Int) {
    erg answer = chosen(k: k);
    println(int: case dat answer { Result.Ok(n) => n, Result.Err(e) => 100 + e, });
}
verb of_any[T](dat t: T) -> Int { erg bytes = Buffer[SIZE + 2]; return held(bytes: abs bytes); }
verb main() -> Int {
    shown(k: 1);
    shown(k: 2);
    shown(k: 3);
    erg shelf = Shelf { places: 5, };
    erg by_role = Buffer[size(self: abs shelf)];
    println(int: held(bytes: abs by_role));
    erg by_constant = Buffer[twice(n: SIZE)];
    println(int: held(bytes: abs by_constant));
    println(int: of_any(t: 3));
    return 0;
}
";
    assert_prints("lengths", source, "3 105 99 5 8 6");
}

/// The length of a buffer ends the range of its checksum as the number that it is; a range that the
/// buffer does not have gives `-1`.
///
/// REQ-TYPE-0086
/// GitHub issue #365
#[test]
fn the_length_of_a_buffer_ends_the_range_of_its_checksum() {
    let source = "
verb main() -> Int {
    erg bytes = Buffer[4];
    for erg i in 0..4 { bytes[i] = 97u8 + i as u8; }
    erg n = buffer_length(buffer: abs bytes);
    erg first = 1;
    println(int: crc32(buffer: abs bytes, start: 0, end: n));
    println(int: crc32(buffer: abs bytes, start: 0, end: 4));
    println(int: crc32(buffer: abs bytes, start: first, end: n - 1));
    println(int: crc32(buffer: abs bytes, start: first, end: n + 1));
    println(int: crc32(buffer: abs bytes, start: 0 - first, end: n));
    return 0;
}
";
    assert_prints("checksum", source, "3984772369 3984772369 3265866552 -1 -1");
}

/// A checksum is compared with the number that `crc32` gave, whatever its type. A range that the
/// buffer does not have matches nothing, and neither does a number below zero: not even the `-1`
/// that `crc32` gives for such a range. A frame is judged by the same numbers.
///
/// REQ-TYPE-0086
/// GitHub issue #381
#[test]
fn a_checksum_is_compared_with_a_number_of_any_type() {
    let source = "
verb same(abs b: Buffer, erg first: Int, erg end: Int, erg sum: i64) -> Int {
    return crc32_matches(buffer: abs b, start: first, end: end, expected: sum);
}
verb frame(abs f: Buffer, erg little: Int, erg version: Int, erg first: Int, erg end: Int) -> Int {
    return validate_fixed_frame(buffer: abs f, little: little, version_offset: 0,
        expected_version: version, payload_offset: 2, payload_length: 1, checksum_start: first,
        checksum_end: end, checksum_offset: buffer_length(buffer: abs f) - 4);
}
verb main() -> Int {
    erg b = Buffer[9];
    for erg i in 0..9 { b[i] = 49u8 + i as u8; }
    erg n = buffer_length(buffer: abs b);
    erg sum = crc32(buffer: abs b, start: 0, end: n);
    erg none = crc32(buffer: abs b, start: 0, end: n + 1);
    println(int: sum); println(int: none);
    println(int: crc32_matches(buffer: abs b, start: 0, end: n, expected: sum));
    println(int: crc32_matches(buffer: abs b, start: 0, end: n, expected: sum as u32));
    println(int: crc32_matches(buffer: abs b, start: 1, end: n, expected: sum));
    println(int: crc32_matches(buffer: abs b, start: 0, end: n + 1, expected: none));
    println(int: crc32_matches(buffer: abs b, start: 0, end: n, expected: -1));
    println(int: same(b: abs b, first: 0, end: 9, sum: 3421780262i64) * 10 + same(b: abs b, first: -1, end: 9, sum: -1i64));
    erg f = Buffer[7]; f[0] = 1u8; f[2] = 5u8;
    erg stored = crc32(buffer: abs f, start: 0, end: 3) as u32;
    for erg i in 3..7 { f[i] = (stored % 256u32) as u8; stored = stored / 256u32; }
    println(int: frame(f: abs f, little: 1, version: 1, first: 0, end: 3));
    println(int: frame(f: abs f, little: 1, version: 2, first: 0, end: 3));
    println(int: frame(f: abs f, little: 1, version: 1, first: -1, end: 3));
    println(int: frame(f: abs f, little: 1, version: 1, first: 0, end: 8));
    println(int: frame(f: abs f, little: 0, version: 1, first: 0, end: 3));
    return 0;
}
";
    assert_prints("matched", source, "3421780262 -1 1 1 0 0 0 10 1 0 0 0 0");
}

/// The checksum of one byte of zero is above the limit of an `Int`, and a verb takes it whole.
///
/// REQ-TYPE-0105
#[test]
fn a_checksum_has_all_its_bits() {
    let source = "
verb shown(erg sum: i64) { println(value: sum); }
verb main() -> Int {
    erg bytes = Buffer[1];
    shown(sum: crc32(buffer: abs bytes, start: 0, end: 1));
    shown(sum: crc32(buffer: abs bytes, start: 0, end: 2));
    return 0;
}
";
    assert_prints("bits", source, "3523407757 -1");
}
