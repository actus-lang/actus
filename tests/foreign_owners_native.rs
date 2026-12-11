//! An owner of 64 KiB or more that a C function takes over: the function knows the value, and the
//! verb that calls it knows the block that holds the value.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// REQ-CLEAN-0095
#[test]
fn the_block_of_a_value_that_a_c_function_takes_over_is_released() {
    let source = r#"
struct Text { bytes: Array[u8, 70000], n: Int, }
unsafe extern "C" verb strlen(dat text: Text) -> u64;
unsafe extern "C" verb atoi(erg text: Array[u8, 70000]) -> Int;
verb text(erg n: Int) -> Text {
    erg t = Text { bytes: Array[u8, 70000](), n: n, };
    for erg i in 0..n { t.bytes[i] = 49u8; }
    return t;
}
verb main() -> Int {
    erg one = text(n: 3);
    println(int: strlen(text: dat one) as Int);
    println(int: strlen(text: dat text(n: 4)) as Int);
    println(int: strlen(text: dat Text { bytes: Array[u8, 70000](), n: 4, }) as Int);
    erg row = Array[u8, 70000]();
    row[0] = 50u8;
    println(int: atoi(text: erg row));
    erg two = text(n: 2);
    strlen(text: dat two);
    for erg i in 0..2 { if strlen(text: dat text(n: i)) == 1u64 { continue; } }
    return 0;
}
"#;
    assert_prints("foreign-owners", source, "3 4 0 2");
}
