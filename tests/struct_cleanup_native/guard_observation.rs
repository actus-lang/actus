//! A `case` guard only observes (BUG-0287, ADR-0016, REQ-OWN-0011). A guard that hands over,
//! releases or changes a participant held outside it is rejected; these are the accepted
//! neighbours of the rejected guards. What such a guard makes itself is its own: a value it
//! constructs, a value an arm of a conditional value makes, a binding of a block of the guard.
//! Each program runs on every back end, and valgrind shows that every owner is released
//! exactly once: what the guard made before the arm is chosen, and what the verb holds where
//! the verb ends.

use super::harness::{BACKENDS_BUILT, PRELUDE, run_on_every_backend};

const VERBS: &str = "struct Box2 { erg h: Guarded, n: Int, } enum Wrap { Full(Guarded), Empty, } \
struct Kept { erg w: Wrap, n: Int, } \
verb mk(erg n: Int) -> Guarded { return Guarded { buf: Buffer[8], id: n, }; } \
verb same(dat g: Guarded) -> Guarded { return g; } \
verb hid(abs g: Guarded) -> Int { return g.id; } ";

/// Runs `f`, a verb that is handed the guarded buffer `p` (41 and 42) and the number `k` (1 and
/// 2) and chooses an arm with the guard `guard`: it prints `55` when the guard holds and `56`
/// when it does not. A guarded buffer prints its id when it is released, `p` is released where
/// `f` ends, and `9` is printed after each call.
fn ran(label: &str, guard: &str, expected: &str) {
    let source = format!(
        "{PRELUDE}{VERBS}verb f(dat p: Guarded, erg k: Int) -> Int {{ case k {{ \
         _ if {guard} => {{ println(int: 55); }}, _ => {{ println(int: 56); }}, }}; return 0; }} \
         verb main() -> Int {{ for erg k in 1..3 {{ erg r = f(p: mk(n: 40 + k), k: k); \
         println(int: 9); }} return 5; }}"
    );
    assert_eq!(run_on_every_backend(label, &source, expected, 5), BACKENDS_BUILT);
}

/// A guard that reads a field of the participant or observes it with `abs` leaves it held: it
/// is released once, where the verb ends.
/// BUG-0287, REQ-OWN-0011, REQ-OWN-0012
#[test]
fn a_guard_that_observes_a_participant_leaves_it_held() {
    ran("guard-field", "p.id == 41", "55\n41\n9\n56\n42\n9\n");
    ran("guard-abs-call", "hid(g: abs p) == 41", "55\n41\n9\n56\n42\n9\n");
    ran(
        "guard-observed-in-a-fresh-value",
        "(Box2 { h: mk(n: hid(g: abs p) + 100), n: k, }).n == 1",
        "141\n55\n41\n9\n142\n56\n42\n9\n",
    );
}

/// A value that the guard constructs from fresh values is the guard's own: it is released
/// once, before the arm is chosen, whether the guard holds or not.
/// BUG-0287, REQ-OWN-0011, REQ-OWN-0012
#[test]
fn a_value_that_a_guard_constructs_is_released_once() {
    let fresh = "3\n55\n41\n9\n3\n56\n42\n9\n";
    ran("guard-struct", "(Box2 { h: mk(n: 3), n: k, }).n == 1", fresh);
    ran("guard-payload", "(Kept { w: Wrap.Full(mk(n: 3)), n: k, }).n == 1", fresh);
    ran("guard-dat-of-fresh", "same(g: dat mk(n: 3)).id == 2 + k", fresh);
    ran(
        "guard-two-values",
        "(Box2 { h: mk(n: 3), n: k, }).n == 1 && same(g: dat mk(n: 5)).id == 5",
        "3\n5\n55\n41\n9\n3\n56\n42\n9\n",
    );
}

/// A conditional value in a guard whose arms make fresh values, and a block of it that
/// declares, hands over and releases bindings of its own.
/// BUG-0287, REQ-OWN-0011, REQ-OWN-0017
#[test]
fn what_a_conditional_value_of_a_guard_makes_is_released_once() {
    let arms = "3\n55\n41\n9\n4\n56\n42\n9\n";
    ran(
        "guard-if-arms",
        "(Box2 { h: if k == 1 { mk(n: 3) } else { mk(n: 4) }, n: k, }).n == 1",
        arms,
    );
    ran(
        "guard-case-arms",
        "(Box2 { h: case k { 1 => mk(n: 3), _ => mk(n: 4), }, n: k, }).n == 1",
        arms,
    );
    ran(
        "guard-own-bindings",
        "(Box2 { h: if k == 1 { erg t = mk(n: 2); drop(t); mk(n: 3) } \
         else { erg t = mk(n: 6); erg u = t; u }, n: k, }).n == 1",
        "2\n3\n55\n41\n9\n6\n56\n42\n9\n",
    );
}
