//! What a buffer holds before the program writes into it.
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
