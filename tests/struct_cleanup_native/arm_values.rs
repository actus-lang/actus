//! The value of a conditional that is itself the value of an arm (BUG-0287): an owner named in
//! the inner arm leaves through it and is released once, by whoever holds the value; and what
//! stays accepted beside the rule that a loan leaves through no arm: a lent scalar is copied
//! and a conditional over loans is observed. Each program runs on every back end, and valgrind
//! shows that nothing leaks and nothing is freed twice.

use super::harness::{BACKENDS_BUILT, PRELUDE, run_on_every_backend};

/// Runs `pick`, a verb that is handed the tracker `t` and the number `k` and returns a tracker,
/// with the trackers 1, 2 and 3 and `k` equal to the tracker. After each call `9` is printed
/// and the result is released.
fn picked(label: &str, body: &str, expected: &str) {
    let calls: String = (1..=3)
        .map(|k| {
            format!(
                "erg a{k} = Tracker {{ id: {k}, }}; erg r{k} = pick(t: dat a{k}, k: {k}); \
                 println(int: 9); drop(r{k}); "
            )
        })
        .collect();
    let source = format!(
        "{PRELUDE}verb pick(dat t: Tracker, erg k: Int) -> Tracker {{ {body} }} \
         verb main() -> Int {{ {calls}return 5; }}"
    );
    assert_eq!(run_on_every_backend(label, &source, expected, 5), BACKENDS_BUILT);
}

/// A `case` that ends a branch of a bound `if`. The owner leaves
/// through the inner arm; the paths that do not yield it release it where they end.
/// BUG-0287, REQ-OWN-0017
#[test]
fn an_owner_leaves_through_a_case_that_ends_a_branch_of_a_bound_if() {
    picked(
        "case-in-if",
        "erg got = if k < 3 { case k { 1 => t, _ => Tracker { id: 40, }, } } \
         else { Tracker { id: 50, } }; return got;",
        "9\n1\n2\n9\n40\n3\n9\n50\n",
    );
}

/// Every inner arm and the outer arm yield the owner.
/// BUG-0287, REQ-OWN-0017
#[test]
fn an_owner_that_every_nested_arm_yields_is_released_once() {
    picked(
        "case-in-if-every-arm",
        "erg got = if k < 3 { case k { 1 => t, _ => t, } } else { t }; return got;",
        "9\n1\n9\n2\n9\n3\n",
    );
}

/// A `case` that ends the block of an arm of a bound `case`, and an
/// `if` in an arm of a `case` that is handed on.
/// BUG-0287, REQ-OWN-0017
#[test]
fn an_owner_leaves_through_a_conditional_that_ends_an_arm_of_a_case() {
    picked(
        "case-in-arm-block",
        "erg got = case k { 3 => Tracker { id: 50, }, _ => { println(int: 7); \
         case k { 1 => t, _ => Tracker { id: 40, }, }; }, }; return got;",
        "7\n9\n1\n7\n2\n9\n40\n3\n9\n50\n",
    );
    picked(
        "if-in-case-arm",
        "erg got = case k { 3 => Tracker { id: 50, }, \
         _ => if k == 1 { t } else { Tracker { id: 40, } }, }; \
         erg kept = Pair { a: got, b: Tracker { id: 60, }, }; return kept.a;",
        "60\n9\n1\n2\n60\n9\n40\n3\n60\n9\n50\n",
    );
}

/// Beside the rejected programs: a lent scalar that an
/// arm yields is copied, a conditional over two loans is observed in place, and a statement
/// `case` that names a loan in an arm releases nothing of it.
/// BUG-0287, REQ-VIEW-0056, REQ-COPY-0031
#[test]
fn the_accepted_neighbours_of_an_escaping_arm_leave_the_lent_participants_whole() {
    let source = format!(
        "{PRELUDE}verb scalar(erg flag: Bool, ins n: Int) -> Int {{ \
         erg got = case flag {{ true => n, false => 3, }}; return got; }} \
         verb longer(erg flag: Bool, ins q: Buffer, ins r: Buffer) -> Int {{ \
         abs v = ref (if flag {{ q }} else {{ r }}); return buffer_length(buffer: abs v); }} \
         verb named(erg flag: Bool, ins q: Buffer) -> Int {{ \
         case flag {{ true => q, false => Buffer[1], }}; return 1; }} \
         verb fresh(erg flag: Bool, ins q: Buffer) -> Buffer {{ erg mine = Buffer[7]; \
         return case flag {{ true => mine, false => Buffer[1], }}; }} \
         verb main() -> Int {{ erg z = Buffer[4]; erg y = Buffer[2]; erg k = 5; \
         println(int: scalar(flag: true, n: ins k)); println(int: k); \
         println(int: longer(flag: true, q: ins z, r: ins y)); \
         println(int: longer(flag: false, q: ins z, r: ins y)); \
         println(int: named(flag: true, q: ins z)); \
         erg made = fresh(flag: true, q: ins z); \
         println(int: buffer_length(buffer: abs made)); \
         println(int: buffer_length(buffer: abs z)); return 5; }}"
    );
    let expected = "5\n5\n4\n2\n1\n7\n4\n";
    assert_eq!(run_on_every_backend("arm-neighbours", &source, expected, 5), BACKENDS_BUILT);
}
