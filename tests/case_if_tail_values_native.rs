//! An `if` statement that ends a block arm of a `case` is the value of that arm
//! (REQ-OWN-0111 in ADR-0153, REQ-TYPE-0055 in ADR-0148). Lowering binds that
//! value before the arm ends, like every other value of a block arm, whatever
//! the `if` holds: an `else if` chain, a `String`, an owner, an arm that
//! leaves, another conditional at depth two, and in a returned `case`. Each
//! program runs on every back end that is built in, under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// Scalars and a `String`: a chain, depth two, a leaving arm, an assignment,
/// an argument, a returned `case` and typed arms of `u8`.
const VALUES: &str = r#"
verb chain(erg c: Int, erg k: Int) -> Int {
    erg n: Int = case c { 0 => { if k == 1 { 10; } else if k == 2 { 20; } else { 30; } }, _ => 40, };
    return n;
}
verb deep(erg c: Int, erg k: Int) -> Int {
    erg n: Int = case c {
        0 => { if k == 1 { if c == 0 { 11; } else { 12; } } else { case k { 2 => { if c == 0 { 21; } else { 22; } }, _ => 23, }; } },
        _ => 40,
    };
    return n;
}
verb leaves(erg c: Int, erg k: Int) -> Int {
    erg n: Int = case c { 0 => { if k == 1 { return 100; } else { 5; } }, _ => 6, };
    return n + 1;
}
verb assigned(erg c: Int, erg k: Int) -> Int {
    erg n: Int = 0;
    n = case c { 0 => { if k == 1 { 7; } else { 8; } }, _ => 9, };
    return n;
}
verb same(erg n: Int) -> Int { return n; }
verb argument(erg c: Int, erg k: Int) -> Int {
    return same(n: case c { 0 => { if k == 1 { 13; } else { 14; } }, _ => 15, });
}
verb returned(erg c: Int, erg k: Int) -> Int {
    return case c { 0 => { if k == 1 { 16; } else { 17; } }, _ => 18, };
}
verb narrow(erg c: Int, erg k: Int) -> Int {
    erg b: u8 = 7u8;
    erg n: u8 = case c { 0 => { if k == 1 { b; } else if k == 2 { b + 1u8; } else { b + 2u8; } }, _ => b + 3u8, };
    return n as Int;
}
verb word(erg c: Int, erg k: Int) {
    erg s: String = case c { 0 => { if k == 1 { "one"; } else { "two"; } }, _ => "many", };
    println(string: abs s);
}
verb main() -> Int {
    println(int: chain(c: 0, k: 1) + chain(c: 0, k: 2) + chain(c: 0, k: 3) + chain(c: 1, k: 1));
    println(int: deep(c: 0, k: 1));
    println(int: deep(c: 0, k: 2));
    println(int: deep(c: 0, k: 3));
    println(int: deep(c: 1, k: 1));
    println(int: leaves(c: 0, k: 1) + leaves(c: 0, k: 2) + leaves(c: 1, k: 1));
    println(int: assigned(c: 0, k: 1) + assigned(c: 0, k: 2) + assigned(c: 1, k: 1));
    println(int: argument(c: 0, k: 1) + argument(c: 0, k: 2) + argument(c: 1, k: 1));
    println(int: returned(c: 0, k: 1) + returned(c: 0, k: 2) + returned(c: 1, k: 1));
    println(int: narrow(c: 0, k: 1) + narrow(c: 0, k: 2) + narrow(c: 0, k: 3) + narrow(c: 1, k: 1));
    word(c: 0, k: 1);
    word(c: 0, k: 2);
    word(c: 1, k: 1);
    return 0;
}
"#;

/// A `Token` prints its number when it ends: the token that the `if` hands
/// over lives on in `kept`, a token of the arm ends with the arm, and the
/// tokens that were not chosen end with the verb, the last one first.
const OWNERS: &str = r#"
struct Token { erg id: Int, }
perform Drop for Token { verb drop(ins self: Token) { println(int: self.id); } }
verb choose(erg c: Int, erg k: Int) -> Int {
    erg first = Token { id: 1, };
    erg second = Token { id: 2, };
    erg kept: Token = case c {
        0 => { erg local = Token { id: 3, }; if k == 1 { first; } else { second; } },
        _ => Token { id: 4, },
    };
    println(int: 50 + kept.id);
    return 0;
}
verb deep(erg c: Int, erg k: Int) -> Int {
    erg first = Token { id: 1, };
    erg second = Token { id: 2, };
    erg third = Token { id: 5, };
    erg kept: Token = case c {
        0 => { if k == 1 { erg inner = Token { id: 6, }; if c == 0 { first; } else { second; } } else if k == 2 { second; } else { return 9; } },
        _ => third,
    };
    println(int: 70 + kept.id);
    return 0;
}
verb main() -> Int {
    println(int: 90 + choose(c: 0, k: 1));
    println(int: 0);
    println(int: 90 + choose(c: 0, k: 2));
    println(int: 0);
    println(int: 90 + choose(c: 1, k: 1));
    println(int: 0);
    println(int: 90 + deep(c: 0, k: 1));
    println(int: 0);
    println(int: 90 + deep(c: 0, k: 2));
    println(int: 0);
    println(int: 90 + deep(c: 0, k: 3));
    println(int: 0);
    println(int: 90 + deep(c: 1, k: 1));
    return 0;
}
"#;

/// A returned `case` whose block arm ends with an `if` at depth two.
const RETURNED: &str = r#"
verb give(erg c: Int, erg a: Bool) -> u8 {
    return case c { 0 => { if a { if c == 2 { 255; } else { 5; } } else { 2; } }, _ => 3, };
}
verb word(erg c: Int, erg a: Bool) -> String {
    return case c { 0 => { if a { "left"; } else if c == 0 { "right"; } else { "none"; } }, _ => "other", };
}
verb main() -> Int {
    println(int: give(c: 0, a: true) as Int);
    println(int: give(c: 0, a: false) as Int);
    println(int: give(c: 1, a: true) as Int);
    erg first = word(c: 0, a: true);
    erg second = word(c: 0, a: false);
    erg third = word(c: 1, a: false);
    println(string: abs first);
    println(string: abs second);
    println(string: abs third);
    return 0;
}
"#;

/// REQ-OWN-0111, REQ-TYPE-0055
#[test]
fn an_if_that_ends_a_case_arm_hands_over_a_scalar_or_a_string() {
    assert_prints("if-tail-values", VALUES, "100 11 21 23 40 113 24 42 51 34 one two many");
}

/// REQ-OWN-0111, REQ-TYPE-0055
#[test]
fn an_if_that_ends_a_case_arm_hands_over_an_owner_and_releases_the_rest() {
    assert_prints(
        "if-tail-owners",
        OWNERS,
        "2 3 51 1 90 0 1 3 52 2 90 0 2 1 54 4 90 0 5 2 6 71 1 90 0 5 1 72 2 90 0 5 2 1 99 0 2 1 75 5 90",
    );
}

/// REQ-OWN-0111, REQ-TYPE-0055
#[test]
fn an_if_at_depth_two_that_ends_an_arm_of_a_returned_case_is_returned() {
    assert_prints("if-tail-returned", RETURNED, "5 2 3 left right other");
}
