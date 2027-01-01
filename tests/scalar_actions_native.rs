//! What the actions on scalars do when the program runs: operators, casts, choices, loops, calls,
//! words that are lent, and the console. Each program is made by both lowerings, from the syntax
//! tree and from MIRA (ADR-0148, step M3), on every back end that is built in.
#![cfg(all(unix, debug_assertions))]

#[path = "codegen/both_lowerings.rs"]
mod both_lowerings;

use both_lowerings::{BACKENDS, assert_stops, assert_writes, run};

/// REQ-CG-0117
#[test]
fn an_operator_gives_the_number_of_its_type() {
    let source = "verb main() {
    erg small: i8 = -128;
    println(int: small +% -1);
    println(int: small -| 1);
    println(int: -%small);
    erg odd: u7 = 100;
    println(int: odd +% 60);
    println(int: odd +| 60);
    println(int: ~odd);
    erg number = -17;
    println(int: number / 5);
    println(int: number % 5);
    println(int: number >> 2);
    erg bits: u32 = 240;
    println(int: (bits ^ 255) | (bits << 4) & 1023);
    println(bool: !(number < 0) || number == -17 && bits >= 240);
}
";
    assert_writes(source, "127\n-128\n-128\n32\n127\n27\n-3\n-2\n-5\n783\ntrue\n");
}

/// REQ-CG-0074
#[test]
fn a_number_of_more_than_64_bits_is_whole() {
    let source = "verb main() {
    erg wide: u128 = 340282366920938463463374607431768211455;
    erg low: i128 = -170141183460469231731687303715884105728;
    println(int: (wide >> 100) as u64);
    println(int: (low >> 90) as i64);
    println(bool: wide == 340282366920938463463374607431768211455);
    println(bool: low + 1 == -170141183460469231731687303715884105727);
}
";
    assert_writes(source, "268435455\n-137438953472\ntrue\ntrue\n");
}

/// REQ-CG-0117
#[test]
fn a_float_is_compared_and_negated() {
    let source = "verb least(erg one: f32, erg other: f32) -> f32 {
    return if one < other { one } else { other };
}
verb main() {
    erg tenth: f32 = 0.1;
    erg zero: f64 = 0.0;
    println(bool: least(one: tenth, other: -tenth) == -0.1f32);
    println(bool: -zero == zero);
    println(bool: -zero < zero);
    println(bool: zero >= -1.5);
}
";
    assert_writes(source, "true\ntrue\nfalse\ntrue\n");
}

/// REQ-CG-0118
#[test]
fn every_way_brings_the_value_of_a_participant() {
    let source = "verb collatz(erg start: u64) -> u64 {
    erg value = start;
    erg steps: u64 = 0;
    loop {
        if value == 1 { break; }
        steps += 1;
        if value % 2 == 0 { value = value / 2; continue; }
        value = value * 3 + 1;
    }
    return steps;
}
verb main() {
    erg sum = 0;
    for erg outer in 0..4 {
        for erg inner in 0..10 {
            if inner > outer { break; }
            if inner == 1 { continue; }
            sum = sum + outer * 10 + inner;
        }
    }
    println(int: sum);
    println(int: collatz(start: 27));
    erg name = if sum > 100 { \"large\" } else { \"small\" };
    println(string: name);
}
";
    assert_writes(source, "147\n111\nlarge\n");
}

/// REQ-CG-0119
#[test]
fn what_a_callee_does_to_a_lent_word_comes_back() {
    let source = "verb raise(ins number: Int, ins flag: Bool, erg limit: Int) -> Int {
    if number >= limit { flag = true; return 0; }
    number = number + 1;
    return number * 2;
}
verb rename(ins name: String, abs other: String) {
    name = other;
}
verb twice(ins number: Int) {
    erg flag = false;
    raise(number: ins number, flag: ins flag, limit: 9);
    raise(number: ins number, flag: ins flag, limit: 9);
    if flag { number = -1; }
}
verb main() {
    erg number = 5;
    erg flag = false;
    println(int: raise(number: ins number, flag: ins flag, limit: 6));
    println(bool: flag);
    println(int: raise(number: ins number, flag: ins flag, limit: 6));
    println(bool: flag);
    println(int: number);
    twice(number: ins number);
    println(int: number);
    twice(number: ins number);
    println(int: number);
    erg name = \"one\";
    rename(name: ins name, other: \"two\");
    println(string: name);
}
";
    assert_writes(source, "12\nfalse\n0\ntrue\n6\n8\n-1\ntwo\n");
}

/// REQ-STD-0001, REQ-STD-0010, REQ-STD-0026
#[test]
fn the_console_gets_the_value_in_every_form() {
    let source = "verb main() {
    erg byte: u8 = 200;
    erg wide: u64 = 18446744073709551615;
    erg low: i64 = -9223372036854775808;
    print(int: byte);
    print(string: \",\");
    print(value: low);
    print(format: \"<{}>\", int: wide);
    print(bool: true);
    println(value: wide);
    println(format: \"at {}\", int: byte);
    println(format: \"is {}\", bool: byte == 200);
    println(value: \"end\");
    flush();
}
";
    let expected = "200,-9223372036854775808<18446744073709551615>true18446744073709551615\n\
                    at 200\nis true\nend\n";
    assert_writes(source, expected);
}

/// REQ-CG-0117
#[test]
fn a_type_has_its_size_and_its_alignment() {
    let source = "struct Point { id: u8, at: i64, }
verb main() {
    println(int: size_of[u16]() + align_of[Int]());
    println(int: size_of[Point]());
    println(int: align_of[Point]());
}
";
    assert_writes(source, "6\n16\n8\n");
}

/// REQ-CG-0101, REQ-CG-0117
#[test]
fn an_operator_without_a_number_stops_the_program_where_it_is_written() {
    let overflow = "integer overflow";
    assert_stops("erg a = 2147483647; erg b = a + 1;", overflow, "a + 1");
    assert_stops("erg a: i16 = -32768; a = -a;", overflow, "-a;");
    assert_stops("erg a: u8 = 1; erg b: u8 = 0; a = a / b;", "division by zero", "a / b");
    assert_stops("erg a: u8 = 1; a = a << a + 7;", "shift count out of range", "a << a");
    assert_stops("erg a = 300; erg b = a as u8;", "integer value out of range", "a as u8");
}

/// REQ-CG-0110
#[test]
fn a_loop_ends_after_the_largest_index() {
    let source = "verb main() {
    for erg index in 0..3 { println(int: index); index = 2147483647; }
}
";
    for backend in BACKENDS {
        let done = run(source, backend, "mira");
        assert_eq!((done.stdout.as_str(), done.exit), ("0\n", Some(0)), "{backend}");
    }
}
