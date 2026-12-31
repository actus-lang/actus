//! A participant that is handed over on one path only (ADR-0153): the short form of a
//! conditional releases the owner at the end of each arm that still holds it, as the explicit
//! form does with `drop`. Each program runs in both forms; the output of the `Drop` roles shows
//! that the release runs once, where the arm ends and before the owners that the arm declared,
//! and valgrind shows that nothing leaks and nothing is freed twice.

use super::harness::{BACKENDS_BUILT, PRELUDE, run_on_every_backend};

/// Runs `route`, a verb that is handed the tracker `t` and the number `k`, with the trackers 1,
/// 2 and 3 and `k` equal to the tracker, and prints `9` after each call.
fn routed(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{PRELUDE}verb route(dat t: Tracker, erg k: Int) {{ {body} }} \
verb main() -> Int {{ erg a = Tracker {{ id: 1, }}; erg b = Tracker {{ id: 2, }}; \
erg c = Tracker {{ id: 3, }}; route(t: dat a, k: 1); println(int: 9); \
route(t: dat b, k: 2); println(int: 9); route(t: dat c, k: 3); println(int: 9); return 5; }}"
    );
    assert_eq!(run_on_every_backend(label, &source, expected, 5), BACKENDS_BUILT);
}

/// Runs the short form and the explicit form of a body of `route`; both print `expected`.
fn both_forms(label: &str, short: &str, explicit: &str, expected: &str) {
    routed(&format!("{label}-short"), short, expected);
    routed(&format!("{label}-explicit"), explicit, expected);
}

/// REQ-OWN-0111, REQ-OWN-0112, REQ-OWN-0110
#[test]
fn an_if_without_else_releases_where_the_if_ends() {
    both_forms(
        "if-alone",
        "if k == 1 { sink_tracker(t: dat t); println(int: 70); } println(int: 8);",
        "if k == 1 { sink_tracker(t: dat t); println(int: 70); } else { drop(t); } println(int: 8);",
        "1\n70\n8\n9\n2\n8\n9\n3\n8\n9\n",
    );
}

/// The release is the last statement of the arm, and
/// it runs before the owner that the arm declared is released.
/// REQ-OWN-0111, REQ-OWN-0112, REQ-OWN-0110
#[test]
fn an_else_arm_releases_before_the_owners_that_it_declared() {
    both_forms(
        "if-else",
        "if k == 1 { sink_tracker(t: dat t); } else { erg local = Tracker { id: 50, }; \
println(int: 8); }",
        "if k == 1 { sink_tracker(t: dat t); } else { erg local = Tracker { id: 50, }; \
println(int: 8); drop(t); }",
        "1\n9\n8\n2\n50\n9\n8\n3\n50\n9\n",
    );
}

/// REQ-OWN-0111, REQ-OWN-0112, REQ-OWN-0110
#[test]
fn an_else_if_releases_on_each_path_that_still_holds_the_owner() {
    both_forms(
        "else-if",
        "if k == 1 { sink_tracker(t: dat t); } else if k == 2 { println(int: 20); }",
        "if k == 1 { sink_tracker(t: dat t); } else if k == 2 { println(int: 20); drop(t); } \
else { drop(t); }",
        "1\n9\n20\n2\n9\n3\n9\n",
    );
}

/// REQ-OWN-0111, REQ-OWN-0112, REQ-OWN-0110
#[test]
fn a_case_releases_in_each_arm_that_still_holds_the_owner() {
    both_forms(
        "case-arms",
        "case k { 1 => { sink_tracker(t: dat t); }, 2 => { println(int: 20); }, _ => {}, };",
        "case k { 1 => { sink_tracker(t: dat t); }, 2 => { println(int: 20); drop(t); }, \
_ => { drop(t); }, };",
        "1\n9\n20\n2\n9\n3\n9\n",
    );
}

/// The release stands before the value of the arm,
/// also of an arm written as one expression.
/// REQ-OWN-0111, REQ-OWN-0112, REQ-OWN-0110
#[test]
fn an_arm_with_a_value_releases_before_the_value() {
    both_forms(
        "case-values",
        "erg n = case k { 1 => { sink_tracker(t: dat t); 10; }, 2 => 20, \
_ => { println(int: 30); 30; }, }; println(int: n);",
        "erg n = case k { 1 => { sink_tracker(t: dat t); 10; }, 2 => { drop(t); 20; }, \
_ => { println(int: 30); drop(t); 30; }, }; println(int: n);",
        "1\n10\n9\n2\n20\n9\n30\n3\n30\n9\n",
    );
    both_forms(
        "if-value",
        "erg n = if k == 1 { sink_tracker(t: dat t); 10 } else { println(int: 30); 20 }; \
println(int: n);",
        "erg n = if k == 1 { sink_tracker(t: dat t); 10 } else { println(int: 30); drop(t); 20 }; \
println(int: n);",
        "1\n10\n9\n30\n2\n20\n9\n30\n3\n20\n9\n",
    );
}

/// REQ-OWN-0111, REQ-OWN-0112, REQ-OWN-0110
#[test]
fn a_nested_conditional_releases_at_the_end_of_its_own_arms() {
    both_forms(
        "nested",
        "if k < 3 { if k == 1 { sink_tracker(t: dat t); } println(int: 40); } println(int: 8);",
        "if k < 3 { if k == 1 { sink_tracker(t: dat t); } else { drop(t); } println(int: 40); } \
else { drop(t); } println(int: 8);",
        "1\n40\n8\n9\n2\n40\n8\n9\n3\n8\n9\n",
    );
}

/// Several owners are released last declared first.
/// REQ-OWN-0111, REQ-OWN-0112
#[test]
fn several_owners_are_released_last_declared_first() {
    for (form, body) in [
        ("short", "if k == 1 { sink_tracker(t: dat t); sink_tracker(t: dat u); } println(int: 8);"),
        (
            "explicit",
            "if k == 1 { sink_tracker(t: dat t); sink_tracker(t: dat u); } else { drop(u); drop(t); } \
println(int: 8);",
        ),
    ] {
        let source = format!(
            "{PRELUDE}verb route(dat t: Tracker, dat u: Tracker, erg k: Int) {{ {body} }} \
verb main() -> Int {{ erg a = Tracker {{ id: 1, }}; erg b = Tracker {{ id: 11, }}; \
erg c = Tracker {{ id: 2, }}; erg d = Tracker {{ id: 12, }}; route(t: dat a, u: dat b, k: 1); \
println(int: 9); route(t: dat c, u: dat d, k: 2); println(int: 9); return 5; }}"
        );
        let label = format!("two-owners-{form}");
        let ran = run_on_every_backend(&label, &source, "1\n11\n8\n9\n12\n2\n8\n9\n", 5);
        assert_eq!(ran, BACKENDS_BUILT);
    }
}

/// An arm that holds the owner in part releases the rest.
/// REQ-OWN-0111, REQ-OWN-0115
#[test]
fn an_arm_that_holds_a_part_releases_the_rest() {
    for (form, arm) in [
        ("short", "erg part = p.a; println(int: 8);"),
        ("explicit", "erg part = p.a; println(int: 8); drop(p);"),
    ] {
        let source = format!(
            "{PRELUDE}verb route(dat p: Pair, erg k: Int) {{ \
if k == 1 {{ drop_pair(p: dat p); }} else {{ {arm} }} }} \
verb main() -> Int {{ erg p = Pair {{ a: Tracker {{ id: 1, }}, b: Tracker {{ id: 2, }}, }}; \
erg q = Pair {{ a: Tracker {{ id: 3, }}, b: Tracker {{ id: 4, }}, }}; route(p: dat p, k: 1); \
println(int: 9); route(p: dat q, k: 2); println(int: 9); return 5; }}"
        );
        let label = format!("part-{form}");
        let ran = run_on_every_backend(&label, &source, "2\n1\n9\n8\n4\n3\n9\n", 5);
        assert_eq!(ran, BACKENDS_BUILT);
    }
}

/// An owner of the loop body, and an owner that is
/// given a value again after the conditional.
/// REQ-OWN-0111, REQ-OWN-0112, REQ-OWN-0116
#[test]
fn a_loop_body_and_a_later_assignment_release_once() {
    for (form, otherwise) in [("short", ""), ("explicit", "else { drop(t); }")] {
        let source = format!(
            "{PRELUDE}verb main() -> Int {{ for erg i in 0..3 {{ erg t = Tracker {{ id: i, }}; \
if i == 1 {{ sink_tracker(t: dat t); }} {otherwise} println(int: 8); }} \
erg t = Tracker {{ id: 5, }}; erg k = 2; if k == 1 {{ sink_tracker(t: dat t); }} {otherwise} \
t = Tracker {{ id: 7, }}; println(int: 9); return 5; }}"
        );
        let label = format!("loop-and-assignment-{form}");
        let ran = run_on_every_backend(&label, &source, "0\n8\n1\n8\n2\n8\n5\n9\n7\n", 5);
        assert_eq!(ran, BACKENDS_BUILT);
    }
}

/// Owners of memory are freed once on each path, whole and in part.
/// REQ-OWN-0111, REQ-OWN-0112
#[test]
fn owners_of_memory_are_freed_once_on_each_path() {
    for (form, holder_else, cfg_arm) in [
        ("short", "", "erg part = c.a;"),
        ("explicit", "else { drop(h); }", "erg part = c.a; drop(c);"),
    ] {
        let source = format!(
            "{PRELUDE}verb hold(dat h: Holder, erg k: Int) {{ \
if k == 1 {{ drop_holder(o: dat h); }} {holder_else} }} \
verb split(dat c: Cfg, erg k: Int) -> Int {{ \
erg n = case k {{ 1 => {{ ignore_cfg(c: dat c); 1; }}, _ => {{ {cfg_arm} 2; }}, }}; return n; }} \
verb main() -> Int {{ for erg k in 1..3 {{ hold(h: dat Holder {{ buf: Buffer[8], }}, k: k); \
println(int: split(c: dat Cfg {{ a: Buffer[8], b: Buffer[8], }}, k: k)); }} return 5; }}"
        );
        let label = format!("memory-{form}");
        assert_eq!(run_on_every_backend(&label, &source, "1\n2\n", 5), BACKENDS_BUILT);
    }
}

/// A generic verb is judged with its participant as an
/// owner; each instance releases what its type holds, and an instance at a scalar releases
/// nothing.
/// REQ-OWN-0114, REQ-OWN-0110, REQ-OWN-0111
#[test]
fn a_generic_verb_releases_what_each_instance_holds() {
    let source = format!(
        "{PRELUDE}verb eat[T](dat t: T) {{}} \
verb explicit[T](dat x: T, erg c: Bool) {{ if c {{ eat[T](t: dat x); }} else {{ drop(x); }} \
println(int: 8); }} \
verb short[T](dat x: T, erg c: Bool) -> Int {{ erg n = if c {{ eat[T](t: dat x); 1 }} else {{ 2 }}; \
return n; }} \
verb main() -> Int {{ explicit[Int](x: 3, c: true); explicit[Int](x: 3, c: false); \
erg a = Tracker {{ id: 1, }}; erg b = Tracker {{ id: 2, }}; explicit[Tracker](x: dat a, c: true); \
explicit[Tracker](x: dat b, c: false); println(int: short[Int](x: 3, c: true)); \
erg d = Tracker {{ id: 3, }}; erg e = Tracker {{ id: 4, }}; \
println(int: short[Tracker](x: dat d, c: true)); println(int: short[Tracker](x: dat e, c: false)); \
return 5; }}"
    );
    let expected = "8\n8\n1\n8\n2\n8\n1\n3\n1\n4\n2\n";
    assert_eq!(run_on_every_backend("generic-forms", &source, expected, 5), BACKENDS_BUILT);
}
