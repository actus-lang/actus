//! A loop over an array counts the indexes of the array in the type that its binding has: the one
//! that it declares, or `Int` (ADR-0061). Each program runs on every back end, under valgrind when
//! it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// GitHub issue #244.
/// REQ-TYPE-0074
#[test]
fn the_index_of_a_loop_over_an_array_is_an_int() {
    let source = "
struct Held { cells: Array[Int, 3], }
verb main() -> Int {
    erg held = Held { cells: Array[Int, 3](), };
    for erg i in held.cells {
        if i > -1 { println(int: i / -1); }
        if i - 1 < 0 { println(int: 7); }
        held.cells[i] = i * -2;
    }
    println(int: held.cells[2]);
    return 0;
}
";
    assert_prints("array-loop-int", source, "0 7 -1 -2 -4");
}

/// The end of the range is a number that `u8` does not hold when the array has 256 elements, and
/// the loop ends all the same.
/// GitHub issue #241.
/// REQ-TYPE-0074
#[test]
fn a_loop_over_an_array_counts_with_the_type_of_its_binding() {
    let mut verbs = String::new();
    let mut calls = String::new();
    let mut expected = Vec::new();
    for (place, (integer, capacity)) in [
        ("Int", 5),
        ("Usize", 5),
        ("u64", 5),
        ("i64", 5),
        ("u32", 5),
        ("i32", 5),
        ("u33", 5),
        ("u16", 5),
        ("i16", 5),
        ("u8", 256),
        ("i8", 128),
        ("u3", 8),
        ("i4", 8),
        ("u1", 2),
    ]
    .into_iter()
    .enumerate()
    {
        verbs += &format!(
            "verb count{place}() {{
    erg cells = Array[Int, {capacity}]();
    erg turns = 0;
    for erg i: {integer} in cells {{
        turns += 1;
        if turns > 1000 {{ break; }}
        if i == 1 {{ continue; }}
        cells[i] = i as Int + 1;
    }}
    erg sum = 0;
    for erg i: {integer} in cells {{ sum += cells[i]; }}
    println(int: turns);
    println(int: sum);
}}
"
        );
        calls += &format!("    count{place}();\n");
        expected.push(format!("{capacity} {}", capacity * (capacity + 1) / 2 - 2));
    }
    let source = format!("{verbs}verb main() -> Int {{\n{calls}    return 0;\n}}\n");
    assert_prints("array-loop-types", &source, &expected.join(" "));
}
