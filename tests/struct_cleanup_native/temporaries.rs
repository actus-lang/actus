//! Values that no binding receives (ADR-0125, bug #128): a call result that a
//! statement discards and a call that a field or an element is read from are
//! released at the end of the expression that last reads them. A `?` nested in
//! an expression releases, when it fails, every value its statement already
//! evaluated.

use super::harness::{BACKENDS_BUILT, PRELUDE, run_on_every_backend};

/// `filled` returns a buffer whose first byte is 7, `pair` a `Pair` of the
/// trackers 1 and 2, `track` a tracker with the given id. `tracked` and
/// `count` fail with `Fail.Bad` unless `ok` holds.
const TEMPORARIES: &str = "enum Fail { Bad, } \
verb filled() -> Buffer { erg b: Buffer = Buffer[3]; b[0u32] = 7u8; return b; } \
verb pair() -> Pair { return Pair { a: Tracker { id: 1, }, b: Tracker { id: 2, }, }; } \
verb track(erg id: Int) -> Tracker { return Tracker { id: id, }; } \
verb tracked(erg ok: Bool) -> Result[Tracker, Fail] { if ok { \
return Result[Tracker, Fail].Ok(Tracker { id: 8, }); } return Result[Tracker, Fail].Err(Fail.Bad); } \
verb count(erg ok: Bool) -> Result[Int, Fail] { if ok { return Result[Int, Fail].Ok(10); } \
return Result[Int, Fail].Err(Fail.Bad); } \
verb report(dat r: Result[Int, Fail]) { case dat r { Result.Ok(n) => { println(int: n); }, \
Result.Err(e) => { println(int: 0); }, }; } ";

/// Runs `body` as the body of `main` after the declarations `verbs` and
/// checks its output and memory behaviour on every back end.
fn check_temporaries(label: &str, verbs: &str, body: &str, expected: &str) {
    let source = format!("{PRELUDE}{TEMPORARIES}{verbs}verb main() -> Int {{ {body} return 5; }}");
    assert_eq!(run_on_every_backend(label, &source, expected, 5), BACKENDS_BUILT);
}

/// REQ-CLEAN-0040, REQ-CLEAN-0041
#[test]
fn a_discarded_call_result_is_released_at_the_end_of_its_statement() {
    check_temporaries("discarded-buffer", "", "filled(); println(int: 9);", "9\n");
    check_temporaries("discarded-drop", "", "pair(); println(int: 9);", "2\n1\n9\n");
    check_temporaries(
        "discarded-in-branch",
        "",
        "erg n: Int = 1; if n > 0 { pair(); } println(int: 9);",
        "2\n1\n9\n",
    );
}

#[test]
fn the_tail_of_a_returned_arm_written_with_a_semicolon_is_the_value_not_a_temporary() {
    let verbs = "verb choose(dat r: Result[Int, Fail]) -> Pair { return case dat r { \
Result.Ok(n) => { pair(); }, Result.Err(e) => { pair(); }, }; } ";
    check_temporaries(
        "arm-tail",
        verbs,
        "erg yes: Bool = true; erg r: Result[Int, Fail] = count(ok: yes); \
erg p: Pair = choose(r: dat r); println(int: 9);",
        "9\n2\n1\n",
    );
}

/// REQ-CLEAN-0040, REQ-CLEAN-0041
#[test]
fn a_call_read_through_a_field_or_an_element_is_released_after_the_read() {
    check_temporaries(
        "field-of-call",
        "",
        "erg n: Int = pair().a.id; println(int: n);",
        "2\n1\n1\n",
    );
    check_temporaries(
        "element-of-call",
        "",
        "erg byte: u8 = filled()[0u32]; println(int: byte as Int);",
        "7\n",
    );
}

/// REQ-CLEAN-0042, REQ-CLEAN-0043
#[test]
fn a_failing_nested_try_releases_the_values_its_statement_evaluated() {
    let verbs = "verb run(erg ok: Bool) -> Result[Int, Fail] { erg one: Int = 1; \
erg n: Int = track(id: one).id + tracked(ok: ok)?.id; println(int: n); \
erg m: Int = count(ok: ok)? + count(ok: ok)?; return Result[Int, Fail].Ok(m); } ";
    check_temporaries(
        "nested-try",
        verbs,
        "erg yes: Bool = true; erg first: Result[Int, Fail] = run(ok: yes); report(r: dat first); \
erg no: Bool = false; erg second: Result[Int, Fail] = run(ok: no); report(r: dat second);",
        "1\n9\n8\n20\n1\n0\n",
    );
}

/// REQ-CLEAN-0043, REQ-CLEAN-0044
#[test]
fn a_failing_try_in_a_struct_literal_releases_the_fields_built_before_it() {
    let verbs = "verb build(erg ok: Bool) -> Result[Int, Fail] { erg three: Int = 3; \
erg p: Pair = Pair { a: track(id: three), b: tracked(ok: ok)?, }; println(int: 6); \
return Result[Int, Fail].Ok(4); } ";
    check_temporaries(
        "nested-try-literal",
        verbs,
        "erg yes: Bool = true; erg first: Result[Int, Fail] = build(ok: yes); report(r: dat first); \
erg no: Bool = false; erg second: Result[Int, Fail] = build(ok: no); report(r: dat second);",
        "6\n8\n3\n4\n3\n0\n",
    );
}

/// The tracker that a `?` nested in a field read yields lives in its
/// generated local until the end of the verb's scope, like an owner: its
/// `Drop` prints 8 after the statements that follow, also after an inner
/// block, and before the caller reads the result.
///
/// REQ-CLEAN-0045
#[test]
fn the_value_of_a_nested_try_lives_until_the_end_of_its_scope() {
    let verbs = "verb hold(erg ok: Bool) -> Result[Int, Fail] { erg n: Int = tracked(ok: ok)?.id; \
println(int: 6); { println(int: 7); } return Result[Int, Fail].Ok(n + 1); } ";
    check_temporaries(
        "nested-try-scope",
        verbs,
        "erg yes: Bool = true; erg r: Result[Int, Fail] = hold(ok: yes); report(r: dat r);",
        "6\n7\n8\n9\n",
    );
}

/// A value that nothing holds and that an owner is taken out of ends without
/// it when the read is evaluated; the owner belongs to whoever received it.
/// `row()` owns the trackers 1 to 4, `Large` more bytes than a frame holds.
///
/// REQ-CLEAN-0090, REQ-CLEAN-0040
#[test]
fn an_owner_taken_out_of_a_value_that_nothing_holds_leaves_the_rest_to_end() {
    let verbs = "struct Row { erg first: Tracker, erg pair: Pair, erg maybe: Option[Tracker], \
erg bytes: Buffer, n: Int, } \
struct Large { pad: Array[u8, 70000], erg left: Pair, erg right: Tracker, erg wide: Wide, } \
struct Wide { pad: Array[u8, 70000], erg only: Tracker, } \
verb row() -> Row { return Row { first: track(id: 1), pair: Pair { a: track(id: 2), b: track(id: 3), }, \
maybe: Option[Tracker].Some(track(id: 4)), bytes: Buffer[4], n: 8, }; } \
verb large() -> Large { return Large { pad: Array[u8, 70000](), left: pair(), right: track(id: 6), \
wide: Wide { pad: Array[u8, 70000](), only: track(id: 7), }, }; } \
verb first() -> Tracker { return row().first; } \
verb seen(erg t: Tracker) -> Int { return t.id + 50; } ";
    for (label, body, expected) in [
        ("erg", "erg t = row().first; println(int: t.id + 50);", "4 3 2 51 9 1"),
        ("deep", "erg t = row().pair.b; println(int: t.id + 50);", "4 2 1 53 9 3"),
        ("struct", "erg t = (row()).pair; println(int: t.b.id + 50);", "4 1 53 9 3 2"),
        (
            "buffer",
            "erg t = row().bytes; println(int: buffer_length(buffer: abs t));",
            "4 3 2 1 4 9",
        ),
        ("enum", "erg t = row().maybe; drop(t);", "3 2 1 4 9"),
        ("scalar", "println(int: row().n + row().pair.a.id);", "4 3 2 1 4 3 2 1 10 9"),
        ("discarded", "row().pair;", "4 3 2 1 9"),
        ("held", "erg r = row(); abs t = ref r.pair; println(int: t.a.id + 50);", "52 9 4 3 2 1"),
        ("returned", "erg t = first(); println(int: t.id + 50);", "4 3 2 51 9 1"),
        (
            "field",
            "erg p = Pair { a: row().first, b: row().pair.a, }; println(int: p.b.id + 50);",
            "4 3 2 4 3 1 52 9 2 1",
        ),
        (
            "assigned",
            "erg p = pair(); p.a = row().first; println(int: p.a.id + 50);",
            "4 3 2 1 51 9 2 1",
        ),
        ("payload", "erg o = Option[Tracker].Some(row().first); drop(o);", "4 3 2 1 9"),
        ("dat", "sink_tracker(t: dat row().first);", "4 3 2 1 9"),
        ("no role", "sink_tracker(t: row().pair.b);", "4 2 1 3 9"),
        ("erg argument", "println(int: seen(t: erg row().first));", "4 3 2 1 51 9"),
        (
            "reassigned",
            "erg t = track(id: 5); t = row().first; println(int: t.id + 50);",
            "4 3 2 5 51 9 1",
        ),
        (
            "literal",
            "erg t = Pair { a: track(id: 5), b: track(id: 6), }.b; println(int: t.id + 50);",
            "5 56 9 6",
        ),
        (
            "branches",
            "erg n = 1; erg t = if n == 1 { row().first } else { row().pair.a }; println(int: t.id + 50);",
            "4 3 2 51 9 1",
        ),
        (
            "held branches",
            "erg n = 2; abs t = ref case n { 1 => { erg r = row(); r.first; }, \
_ => { erg r = row(); r.pair.b; }, }; println(int: t.id + 50);",
            "4 2 1 53 9 3",
        ),
        (
            "root",
            "erg n = 1; erg t = (if n == 1 { pair() } else { pair() }).b; println(int: t.id + 50);",
            "1 52 9 2",
        ),
        (
            "scalar root",
            "erg n = 1; println(int: (if n == 1 { pair() } else { pair() }).b.id + 50);",
            "2 1 52 9",
        ),
        (
            "loop",
            "for erg i in 0..2 { erg t = row().first; println(int: t.id + i + 50); }",
            "4 3 2 51 1 4 3 2 52 1 9",
        ),
        ("large", "erg t = large().left; println(int: t.b.id + 50);", "7 6 52 9 2 1"),
        ("large field", "erg t = large().wide; println(int: t.only.id + 50);", "6 2 1 57 9 7"),
        (
            "large held",
            "erg l = large(); abs t = ref l.wide; println(int: t.only.id + 50);",
            "57 9 7 6 2 1",
        ),
        (
            "large literal",
            "erg t = Wide { pad: Array[u8, 70000](), only: track(id: 7), }.only; println(int: t.id);",
            "7 9 7",
        ),
    ] {
        let expected = format!("{}\n", expected.replace(' ', "\n"));
        let label = format!("taken-{}", label.replace(' ', "-"));
        check_temporaries(&label, verbs, &format!("{body} println(int: 9);"), &expected);
    }
}

/// Parentheses change nothing: an owner or a field in them is handed over, observed, released and
/// read as it is without them.
///
/// REQ-PARSE-0006
#[test]
fn parentheses_around_a_participant_change_nothing() {
    let verbs = "verb id(abs t: Tracker) -> Int { return t.id + 50; } \
verb own(erg t: Tracker) -> Int { return t.id + 60; } \
verb made() -> Pair { erg p = pair(); return (p); } ";
    for (label, body, expected) in [
        ("owner", "erg p = pair(); erg q = (p); println(int: q.a.id);", "1 9 2 1"),
        ("field", "erg p = pair(); erg t = (p.a); println(int: t.id + 50);", "51 9 1 2"),
        ("owner of a field", "erg p = pair(); erg t = (p).a; println(int: t.id + 50);", "51 9 1 2"),
        (
            "assigned",
            "erg p = pair(); erg q = pair(); q = ((p)); println(int: q.b.id);",
            "2 1 2 9 2 1",
        ),
        ("argument", "erg p = pair(); println(int: count_pair(p: dat (p)));", "2 1 5 9"),
        ("erg argument", "erg p = pair(); println(int: own(t: erg (p).a));", "1 61 9 2"),
        ("erg arguments", "erg p = pair(); own(t: erg p.b); own(t: erg (p.a));", "2 1 9"),
        (
            "observed",
            "erg p = pair(); println(int: id(t: abs (p.a)) + id(t: abs (p).b));",
            "103 9 2 1",
        ),
        ("literal", "erg t = track(id: 4); erg p = Pair { a: (t), b: (track(id: 5)), };", "9 5 4"),
        ("payload", "erg t = track(id: 4); erg o = Option[Tracker].Some((t)); drop(o);", "4 9"),
        ("returned", "erg p = made(); println(int: p.a.id);", "1 9 2 1"),
        ("discarded", "(pair());", "2 1 9"),
        ("arm", "erg n = 1; erg q = if n == 1 { (pair()) } else { ((pair())) };", "9 2 1"),
        (
            "subject",
            "erg p = pair(); erg o = Option[Pair].Some(p); \
case dat (o) { Option.Some(q) => { println(int: q.a.id); }, Option.None => {}, };",
            "1 2 1 9",
        ),
    ] {
        let expected = format!("{}\n", expected.replace(' ', "\n"));
        let label = format!("parentheses-{}", label.replace(' ', "-"));
        check_temporaries(&label, verbs, &format!("{body} println(int: 9);"), &expected);
    }
}

/// Each specialization of a generic verb ends the values that nothing holds.
///
/// REQ-CLEAN-0090, REQ-CLEAN-0040
#[test]
fn every_specialization_ends_the_values_that_nothing_holds() {
    let verbs = "struct Kept[T] { erg item: T, erg by: Tracker, } \
verb keep[T](dat item: T) -> Kept[T] { return Kept[T] { item: item, by: track(id: 5), }; } \
verb back[T](dat item: T) -> T { return keep(item: dat item).item; } \
verb gone[T](dat item: T) -> Int { return keep(item: dat item).by.id; } ";
    let body = "erg a = back(item: dat track(id: 1)); erg b = back(item: dat pair()); \
println(int: gone(item: dat track(id: 3))); println(int: gone(item: dat pair())); \
println(int: a.id + b.b.id);";
    check_temporaries("taken-generic", verbs, body, "5\n5\n5\n3\n5\n5\n2\n1\n5\n3\n2\n1\n1\n");
}
