//! Arrays are released element by element, last element first.

use super::harness::check;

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
