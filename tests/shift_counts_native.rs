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
