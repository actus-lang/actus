//! Struct owners and `dat` parameters: released at the end of their scope,
//! by an explicit `drop`, and partially after a field was moved out; a
//! value's own `Drop` runs before its fields, which run in reverse order.

use super::harness::{
    BACKENDS_BUILT, CFG, DEEP, DUO, GUARDED, HOLDER, NEST, PAIR, PRELUDE, check,
    run_on_every_backend,
};

/// REQ-CLEAN-0018
#[test]
fn a_dat_parameter_nothing_consumed_releases_its_buffers() {
    check("dat-buffers", &format!("{CFG} ignore_cfg(c: dat c); println(int: 9);"), "9\n");
}

/// REQ-CLEAN-0026
#[test]
fn a_dat_parameter_with_a_drop_contract_runs_it_and_releases_its_fields() {
    check(
        "dat-contract",
        &format!("{GUARDED} ignore_guarded(g: dat g); println(int: 9);"),
        "7\n9\n",
    );
}

/// REQ-CLEAN-0027
#[test]
fn a_dat_parameter_with_drop_role_fields_runs_their_drops_in_reverse_order() {
    check(
        "dat-drop-fields",
        &format!("{PAIR} ignore_pair(p: dat p); println(int: 9);"),
        "2\n1\n9\n",
    );
}

#[test]
fn a_dat_parameter_with_nested_buffers_releases_all_of_them() {
    check("dat-nested", &format!("{NEST} ignore_nest(n: dat n); println(int: 9);"), "9\n");
}

/// REQ-CLEAN-0018
#[test]
fn a_local_struct_with_two_buffers_is_released_at_return() {
    check("local-buffers", CFG, "");
}

#[test]
fn a_local_struct_with_drop_role_fields_is_released_at_scope_end() {
    check("local-drop-fields", &format!("{PAIR} println(int: 9);"), "9\n2\n1\n");
}

/// REQ-CLEAN-0005
#[test]
fn a_local_struct_with_a_drop_contract_runs_it_then_releases_its_buffer() {
    check("local-contract", &format!("{GUARDED} println(int: 9);"), "9\n7\n");
}

#[test]
fn dropping_a_dat_parameter_with_a_buffer_field_releases_the_buffer() {
    check("drop-dat-buffer", &format!("{HOLDER} drop_holder(o: dat h); println(int: 9);"), "9\n");
}

#[test]
fn dropping_a_dat_parameter_with_drop_role_fields_runs_their_drops() {
    check(
        "drop-dat-drop-fields",
        &format!("{PAIR} drop_pair(p: dat p); println(int: 9);"),
        "2\n1\n9\n",
    );
}

#[test]
fn dropping_a_dat_parameter_with_a_drop_contract_runs_it_and_releases_the_buffer() {
    check(
        "drop-dat-contract",
        &format!("{GUARDED} drop_guarded(g: dat g); println(int: 9);"),
        "7\n9\n",
    );
}

#[test]
fn an_explicit_drop_of_a_local_with_drop_role_fields_runs_their_drops() {
    check("drop-local-drop-fields", &format!("{PAIR} drop(p); println(int: 9);"), "2\n1\n9\n");
}

#[test]
fn an_explicit_drop_of_a_local_with_a_drop_contract_runs_it_and_releases_the_buffer() {
    check("drop-local-contract", &format!("{GUARDED} drop(g); println(int: 9);"), "7\n9\n");
}

/// REQ-CLEAN-0034
#[test]
fn an_explicit_drop_of_a_local_struct_releases_every_buffer() {
    check(
        "drop-local-buffers",
        &format!("{CFG} drop(c); {HOLDER} drop(h); println(int: 9);"),
        "9\n",
    );
}

/// REQ-OWN-0019
#[test]
fn a_nested_struct_releases_the_buffer_of_the_struct_it_holds() {
    check("nested-buffers", &format!("{NEST} println(int: 9);"), "9\n");
}

/// REQ-CLEAN-0027
#[test]
fn a_nested_struct_cleans_up_in_reverse_declaration_order_recursively() {
    check("nested-drop-fields", &format!("{DEEP} println(int: 9);"), "9\n3\n2\n1\n");
}

/// REQ-CLEAN-0013
#[test]
fn a_partially_moved_local_releases_only_the_fields_it_still_owns() {
    check(
        "partial-local",
        &format!("{PAIR} sink_tracker(t: dat p.a); println(int: 9);"),
        "1\n9\n2\n",
    );
}

/// REQ-CLEAN-0019, REQ-CLEAN-0107
/// GitHub issue #419
#[test]
fn an_owner_whose_part_was_put_back_runs_its_own_drop() {
    check(
        "partial-contract",
        &format!("{DUO} sink_tracker(t: dat u.b); u.b = Tracker {{ id: 3, }}; println(int: 9);"),
        "2\n9\n0\n3\n1\n",
    );
}

/// REQ-CLEAN-0027
#[test]
fn an_owner_runs_its_own_drop_before_its_fields_in_reverse_order() {
    check("drop-order", &format!("{DUO} {PAIR} println(int: 9);"), "9\n2\n1\n0\n2\n1\n");
}

/// A struct whose fields are named like cleanup verbs, next to free verbs of the same names that
/// take the struct, has no destructor: only a `perform Drop` declares one. Its buffer field is
/// still released once, and none of the verbs runs.
///
/// REQ-CLEAN-0010
#[test]
fn a_field_named_like_a_cleanup_verb_declares_no_destructor() {
    let source = format!(
        "{PRELUDE}struct Handle {{ close: Int, release: Int, erg free: Buffer, }} \
verb close(ins self: Handle) {{ println(int: 91); }} \
verb release(ins self: Handle) {{ println(int: 92); }} \
verb main() -> Int {{ erg h: Handle = Handle {{ close: 1, release: 2, free: Buffer[1], }}; \
println(int: h.close + h.release); return 5; }}"
    );
    assert_eq!(run_on_every_backend("field-names", &source, "3\n", 5), BACKENDS_BUILT);
}

/// A drop contract and a method of another role call a generic verb on other types: the call
/// is bound to its specialization in a performed method as in a verb, so the program builds,
/// and the `dat` argument is released at the end of the specialization.
///
/// BUG-0230
#[test]
fn a_performed_method_calls_a_generic_verb() {
    let source = format!(
        "{PRELUDE}verb consume[T](dat x: T) {{ }} struct Node {{ id: Int, }} \
role Speaker {{ verb speak(abs self: Self) -> Int; }} \
perform Drop for Node {{ verb drop(ins self: Node) {{ println(int: self.id); \
consume[Tracker](x: dat Tracker {{ id: self.id + 100, }}); \
erg bytes: Buffer = Buffer[8]; consume[Buffer](x: dat bytes); }} }} \
perform Speaker for Node {{ verb speak(abs self: Node) -> Int {{ \
consume[Tracker](x: dat Tracker {{ id: self.id + 200, }}); return self.id + 10; }} }} \
verb main() -> Int {{ erg n = Node {{ id: 1, }}; println(int: speak(self: abs n)); return 5; }}"
    );
    let ran = run_on_every_backend("performed-generic-call", &source, "201\n11\n1\n101\n", 5);
    assert_eq!(ran, BACKENDS_BUILT);
}

/// The fields of a literal may be written in any order: their values are made in the order
/// written, each is stored in its own field, and the struct releases them last declared first.
/// The payload fields of a variant and the fields of a nested literal are written the same way.
///
/// REQ-CG-0038, REQ-CLEAN-0027
#[test]
fn the_fields_of_a_literal_are_written_in_any_order() {
    let source = format!(
        "{PRELUDE}struct Row {{ erg first: Tracker, n: Int, erg mid: Pair, small: u8, erg last: Tracker, }} \
enum Cell {{ Both {{ left: Tracker, count: Int, right: Tracker, }}, None, }} \
verb made(erg id: Int) -> Tracker {{ println(int: id + 100); return Tracker {{ id: id, }}; }} \
verb show(abs row: Row) {{ println(int: row.first.id * 1000 + row.n * 100 + row.mid.a.id * 10 + (row.small as Int)); }} \
verb main() -> Int {{ \
erg row = Row {{ small: 4u8, last: made(id: 5), mid: Pair {{ b: made(id: 4), a: made(id: 3), }}, first: made(id: 1), n: 2, }}; \
show(row: abs row); \
erg cell = Cell.Both(right: made(id: 7), count: 8, left: made(id: 6)); \
case abs cell {{ Cell.Both(left: l, count: c, right: r) => {{ println(int: l.id * 100 + c * 10 + r.id); }}, Cell.None => {{ }}, }}; \
return 5; }}"
    );
    let expected = "105\n104\n103\n101\n1234\n107\n106\n687\n7\n6\n5\n4\n3\n1\n";
    assert_eq!(run_on_every_backend("field-order", &source, expected, 5), BACKENDS_BUILT);
}

/// GitHub issue #343: the drop contract of a part without bytes, which stands first, last, in an
/// array or in a payload, runs in the order of the release, and before a new value is stored in a
/// field, in an element or through a loan.
///
/// REQ-CLEAN-0100, REQ-CLEAN-0027
#[test]
fn a_part_without_bytes_runs_its_drop_contract() {
    let source = format!(
        "{PRELUDE}struct Stamp {{ }} \
perform Drop for Stamp {{ verb drop(ins self: Stamp) {{ println(int: 77); }} }} \
struct Stamped {{ first: Stamp, t: Tracker, last: Stamp, }} struct Row {{ all: Array[Stamp, 2], n: Int, }} \
verb look(abs o: Option[Stamp]) -> Int {{ return case abs o {{ _ => 0, }}; }} \
verb count(erg id: Int) -> Int {{ erg m = Stamped {{ first: Stamp {{ }}, t: Tracker {{ id: id, }}, last: Stamp {{ }}, }}; \
m.last = Stamp {{ }}; println(int: 0); return m.t.id; }} \
verb renew(ins m: Stamp) {{ m = Stamp {{ }}; }} \
verb main() -> Int {{ erg row = Array[Stamp, 2](); row[1] = Stamp {{ }}; renew(m: ins row[0]); println(int: 1); \
println(int: count(id: 3)); println(int: Row {{ all: Array[Stamp, 2](), n: 4, }}.n); \
erg some = Option[Stamp].Some(Stamp {{ }}); erg none = Option[Stamp].None; \
return 5 + look(o: abs some) + look(o: abs none); }}"
    );
    let expected = "77\n77\n1\n77\n0\n77\n3\n77\n3\n77\n77\n4\n77\n77\n77\n";
    assert_eq!(run_on_every_backend("no-bytes", &source, expected, 5), BACKENDS_BUILT);
}
