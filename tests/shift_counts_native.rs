//! A shift gives a value of the type of what is shifted, whatever the type of
//! the count is (ADR-0044). The programs run on every back end that is built
//! in, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// The count has every unsigned type, narrower and wider than the value, and the bits that leave
/// the value are gone before it is compared.
/// REQ-CG-0060
#[test]
fn a_shift_has_the_type_of_the_value_that_is_shifted() {
    for count in ["u8", "u16", "u32", "u64", "Usize"] {
        for (shifted, value, expected) in [
            ("u8", "200", "144 1 100"),
            ("u16", "40000", "14464 0 20000"),
            ("Int", "72", "144 1 36"),
            ("i64", "72", "144 1 36"),
        ] {
            let source = format!(
                "verb left(erg k: {shifted}, erg n: {count}) -> {shifted} {{ return k << n; }}
verb right(erg k: {shifted}, erg n: {count}) -> {shifted} {{ erg x = k >> n; return x; }}
verb wraps(erg k: {shifted}, erg n: {count}) -> Int {{ return if (k << n) == 144 {{ 1 }} else {{ 0 }}; }}
verb main() -> Int {{
    println(int: left(k: {value}, n: 1) as Int);
    println(int: wraps(k: {value}, n: 1));
    println(int: right(k: {value}, n: 1) as Int);
    return 0;
}}
"
            );
            assert_prints(&format!("shift-{shifted}-{count}"), &source, expected);
        }
    }
}

/// A field, an element, a byte and a field of a `pack` are shifted by a count of another type, and
/// a count past the width of the place stops the program.
/// GitHub issue #364
/// REQ-CG-0084
#[test]
fn a_place_is_shifted_by_a_count_of_another_type() {
    for count in ["u8", "u16", "u32", "u64", "Usize"] {
        let source = format!(
            "struct Mask {{ n: Int, m: i64, }}
pack Word {{ erg storage: u32; layout little; fields {{ erg low: u16 at 0; erg high: Array[u8, 2] at 16; }} }}
verb main() -> Int {{
    erg count: {count} = 2;
    erg mask = Mask {{ n: 3, m: 40, }};
    mask.n <<= count;
    mask.m >>= count;
    erg xs = Array[i32, 2]();
    xs[1] = 5;
    xs[1] <<= count + 1;
    erg bytes = Buffer[2];
    bytes[1] = 200u8;
    bytes[1] <<= count;
    erg word = Word {{ storage: 0, }};
    word.low = 40000;
    word.low <<= count;
    word.high[1] = 129;
    word.high[1] >>= count;
    println(int: mask.n);
    println(int: mask.m);
    println(int: xs[1]);
    println(int: bytes[1]);
    println(int: word.low);
    println(int: word.high[1]);
    return 0;
}}
"
        );
        assert_prints(&format!("shifted-places-{count}"), &source, "12 10 40 32 28928 32");
    }
}
