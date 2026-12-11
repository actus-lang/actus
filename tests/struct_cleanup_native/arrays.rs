//! Arrays are released element by element, last element first.

use super::harness::{BACKENDS_BUILT, PRELUDE, check, run_on_every_backend};

#[test]
fn an_array_of_buffers_releases_every_element() {
    check(
        "array-buffers",
        "erg a: Buffer = Buffer[1]; erg b: Buffer = Buffer[1]; \
erg slots: Array[Buffer, 2] = Array[Buffer, 2](); slots[0u32] = a; slots[1u32] = b; println(int: 9);",
        "9\n",
    );
}

#[test]
fn an_array_of_drop_structs_runs_the_drop_of_every_element() {
    check(
        "array-trackers",
        "erg trackers: Array[Tracker, 2] = Array[Tracker, 2](); println(int: 9);",
        "9\n0\n0\n",
    );
}

#[test]
fn a_struct_holding_an_array_of_buffers_releases_every_element() {
    check(
        "array-field",
        "erg a: Buffer = Buffer[1]; erg slots: Array[Buffer, 2] = Array[Buffer, 2](); \
slots[1u32] = a; erg shelf: Shelf = Shelf { slots: slots, }; println(int: 9);",
        "9\n",
    );
}

/// Three trackers with distinct ids; the assignments release the zeroed
/// trackers the array started with (`0` each), then the scope end prints the
/// ids last element first.
const THREE_TRACKERS: &str = "erg t: Array[Tracker, 3] = Array[Tracker, 3](); \
t[0u32] = Tracker { id: 1, }; t[1u32] = Tracker { id: 2, }; t[2u32] = Tracker { id: 3, }; ";

/// REQ-CLEAN-0033
#[test]
fn an_array_releases_its_elements_last_element_first_at_the_end_of_its_scope() {
    let body = format!("{THREE_TRACKERS}println(int: 9);");
    check("array-order-scope", &body, "0\n0\n0\n9\n3\n2\n1\n");
}

/// REQ-CLEAN-0033
#[test]
fn an_array_releases_its_elements_last_element_first_on_an_early_return() {
    let body = format!("{THREE_TRACKERS}if true {{ return 5; }} println(int: 9);");
    check("array-order-return", &body, "0\n0\n0\n3\n2\n1\n");
}

/// Arrays inside arrays, structs, options and enums: each array releases its elements last
/// element first, each element releases its own parts, and an element that holds nothing, such
/// as `None` or a variant without a payload, releases nothing.
///
/// REQ-CLEAN-0033, REQ-CLEAN-0027, REQ-CLEAN-0032
#[test]
fn arrays_inside_other_values_release_their_elements_last_element_first() {
    let declarations = "struct Cell { erg pair: Pair, erg more: Option[Array[Tracker, 2]], } \
struct Board { erg rows: Array[Array[Option[Tracker], 3], 2], erg last: Tracker, } \
enum Side { Many(Array[Tracker, 2]), One(Tracker), None, } ";
    let body = "erg a = Array[Cell, 2](); \
a[0].pair.a.id = 11; a[0].pair.b.id = 12; a[1].pair.a.id = 21; a[1].pair.b.id = 22; \
erg two = Array[Tracker, 2](); two[0].id = 31; two[1].id = 32; \
a[1].more = Option[Array[Tracker, 2]].Some(two); \
println(int: 100); \
erg b = Board { rows: Array[Array[Option[Tracker], 3], 2](), last: Tracker { id: 49, }, }; \
b.rows[0][2] = Option[Tracker].Some(Tracker { id: 42, }); \
b.rows[1][0] = Option[Tracker].Some(Tracker { id: 43, }); \
b.rows[1][1] = Option[Tracker].Some(Tracker { id: 44, }); \
erg many = Array[Tracker, 2](); many[0].id = 51; many[1].id = 52; \
erg sides = Array[Side, 4](); println(int: 200); \
sides[0] = Side.Many(many); sides[2] = Side.One(Tracker { id: 53, }); sides[1] = Side.None; sides[3] = Side.None; \
println(int: 300); drop(b); println(int: 400);";
    let source = format!("{PRELUDE}{declarations}verb main() -> Int {{ {body} return 5; }}");
    // `sides` starts with four zeroed `Many`, which the assignments release.
    let expected = [
        "100", "200", "0", "0", "0", "0", "0", "0", "0", "0", "300", "49", "44", "43", "42", "400",
        "53", "52", "51", "32", "31", "22", "21", "12", "11", "",
    ];
    let expected = expected.join("\n");
    assert_eq!(run_on_every_backend("array-nested", &source, &expected, 5), BACKENDS_BUILT);
}
