//! The exits of a scope: `return` (also one whose operand or `case` arm moves
//! the owner), `break`, `continue`, the end of an `if` branch, the value of a
//! branch, and an assignment that replaces an owner's value.

use super::harness::{
    BACKENDS_BUILT, CFG, GUARDED, HOLDER, PAIR, PRELUDE, check, run_on_every_backend,
};

/// REQ-CLEAN-0002, REQ-CLEAN-0022, REQ-CLEAN-0056, REQ-CLEAN-0065, REQ-CLEAN-0066
#[test]
fn an_early_return_cleans_up_every_owned_aggregate_once() {
    let source = format!(
        "{PRELUDE}verb pick() -> Int {{ {CFG} {PAIR} {GUARDED} erg n: Int = 1; \
if n > 0 {{ return 5; }} println(int: 8); return 6; }} \
verb main() -> Int {{ erg r: Int = pick(); println(int: 9); return r; }}"
    );
    assert_eq!(run_on_every_backend("early-return", &source, "7\n2\n1\n9\n", 5), BACKENDS_BUILT);
}

/// REQ-CLEAN-0002, REQ-CLEAN-0065, REQ-CLEAN-0066
#[test]
fn a_break_cleans_up_the_aggregates_of_the_loop_body_once() {
    check(
        "break",
        &format!("loop {{ {CFG} {PAIR} println(int: 8); break; }} println(int: 9);"),
        "8\n2\n1\n9\n",
    );
}

/// REQ-CLEAN-0025, REQ-CLEAN-0060, REQ-CLEAN-0062
#[test]
fn a_dat_parameter_consumed_on_one_return_path_is_cleaned_up_once_on_each_path() {
    for (label, condition, expected) in
        [("param-taken", 1, "2\n1\n9\n"), ("param-fallthrough", 0, "8\n2\n1\n9\n")]
    {
        let source = format!(
            "{PRELUDE}verb route(dat p: Pair) -> Int {{ erg n: Int = {condition}; \
if n > 0 {{ drop_pair(p: dat p); return 1; }} println(int: 8); return 0; }} \
verb main() -> Int {{ {PAIR} route(p: dat p); println(int: 9); return 5; }}"
        );
        assert_eq!(run_on_every_backend(label, &source, expected, 5), BACKENDS_BUILT);
    }
}

/// REQ-CLEAN-0025
#[test]
fn a_local_consumed_on_one_return_path_is_cleaned_up_once_on_each_path() {
    for (label, condition, expected) in
        [("local-taken", 1, "2\n1\n9\n"), ("local-fallthrough", 0, "8\n2\n1\n9\n")]
    {
        let source = format!(
            "{PRELUDE}verb route() -> Int {{ {PAIR} erg n: Int = {condition}; \
if n > 0 {{ drop_pair(p: dat p); return 1; }} println(int: 8); return 0; }} \
verb main() -> Int {{ route(); println(int: 9); return 5; }}"
        );
        assert_eq!(run_on_every_backend(label, &source, expected, 5), BACKENDS_BUILT);
    }
}

/// REQ-CLEAN-0022, REQ-CLEAN-0077
#[test]
fn a_loop_that_returns_cleans_up_the_owners_of_every_scope_it_leaves() {
    let source = format!(
        "{PRELUDE}verb search() -> Int {{ {CFG} erg n: Int = 0; \
loop {{ {PAIR} n += 1; if n > 1 {{ return n; }} println(int: 8); }} return 0; }} \
verb main() -> Int {{ erg r: Int = search(); println(int: 9); return 5; }}"
    );
    assert_eq!(
        run_on_every_backend("loop-return", &source, "8\n2\n1\n2\n1\n9\n", 5),
        BACKENDS_BUILT
    );
}

/// REQ-CLEAN-0023, REQ-CLEAN-0059, REQ-CLEAN-0060
#[test]
fn a_return_whose_operand_moves_the_owner_does_not_release_it_again() {
    let source = format!(
        "{PRELUDE}verb relay() -> Int {{ {PAIR} return count_pair(p: dat p); }} \
verb main() -> Int {{ erg r: Int = relay(); println(int: r); return 5; }}"
    );
    assert_eq!(run_on_every_backend("return-moves", &source, "2\n1\n5\n", 5), BACKENDS_BUILT);
}

/// REQ-CG-0001, REQ-CG-0112, REQ-CLEAN-0025
#[test]
fn a_returned_case_releases_an_owner_only_where_no_arm_moved_it() {
    for (label, flag, expected) in
        [("case-arm-moves", "true", "2\n1\n5\n"), ("case-arm-diverges", "false", "2\n1\n7\n")]
    {
        let source = format!(
            "{PRELUDE}verb route(erg flag: Bool) -> Int {{ {PAIR} \
return case flag {{ true => count_pair(p: dat p), _ => {{ return 7; }}, }}; }} \
verb main() -> Int {{ erg f: Bool = {flag}; erg r: Int = route(flag: erg f); println(int: r); return 5; }}"
        );
        assert_eq!(run_on_every_backend(label, &source, expected, 5), BACKENDS_BUILT);
    }
}

/// REQ-CLEAN-0022, REQ-CLEAN-0065
#[test]
fn a_continue_releases_the_owners_of_the_iteration_it_ends() {
    check(
        "continue",
        &format!(
            "erg i: Int = 0; loop {{ i += 1; if i > 2 {{ break; }} {CFG} \
erg t: Tracker = Tracker {{ id: i, }}; if i == 1 {{ continue; }} println(int: 8); }} println(int: 9);"
        ),
        "1\n8\n2\n9\n",
    );
}

/// REQ-CLEAN-0003
#[test]
fn an_owner_declared_in_an_if_branch_is_released_where_the_branch_ends() {
    check(
        "branch-owner",
        "erg n: Int = 1; if n > 0 { erg t: Tracker = Tracker { id: 3, }; erg b: Buffer = Buffer[1]; \
println(int: 8); } else { erg t: Tracker = Tracker { id: 4, }; } println(int: 9);",
        "8\n3\n9\n",
    );
}

/// REQ-OWN-0017
#[test]
fn the_value_of_an_if_branch_moves_out_of_the_branch() {
    check(
        "branch-value",
        "erg n: Int = 1; erg kept: Buffer = if n > 0 { erg b: Buffer = Buffer[1]; b } \
else { Buffer[2] }; erg other: Buffer = if n > 1 { Buffer[3] } else { erg c: Buffer = Buffer[4]; \
c }; println(int: 9);",
        "9\n",
    );
}

/// REQ-CLEAN-0035
#[test]
fn an_assignment_releases_the_value_it_replaces() {
    check(
        "replace",
        "erg t: Tracker = Tracker { id: 1, }; t = Tracker { id: 2, }; erg b: Buffer = Buffer[1]; \
b = Buffer[2]; println(int: 9);",
        "1\n9\n2\n",
    );
}

/// REQ-CLEAN-0004
#[test]
fn an_owner_given_back_its_own_moved_value_is_live_again() {
    check(
        "regrow",
        "erg b: Buffer = Buffer[1]; b = grow(b: dat b); b = grow(b: dat b); println(int: 9);",
        "9\n",
    );
}

#[test]
fn a_buffer_reassigned_in_a_loop_releases_each_value_once() {
    check(
        "loop-carried",
        "erg b: Buffer = Buffer[1]; erg i: Int = 0; loop { if i > 2 { break; } b = Buffer[2]; \
i += 1; } println(int: 9);",
        "9\n",
    );
}

/// REQ-CLEAN-0023
#[test]
fn a_returned_field_leaves_its_owner_and_the_rest_is_released_once() {
    let source = format!(
        "{PRELUDE}verb take_a(dat p: Pair) -> Tracker {{ return p.a; }} \
verb take_buf(dat h: Holder) -> Buffer {{ return h.buf; }} \
verb main() -> Int {{ {PAIR} {HOLDER} erg t: Tracker = take_a(p: dat p); \
erg b: Buffer = take_buf(h: dat h); println(int: 9); return 5; }}"
    );
    assert_eq!(run_on_every_backend("returned-field", &source, "2\n9\n1\n", 5), BACKENDS_BUILT);
}

/// `for` loops whose bodies own a tracker and a buffer and leave by
/// `continue`, by a `break` of a nested loop and of the outer loop, and by a
/// `return` from inside a loop: each exit releases the owners of every scope
/// it leaves, once, and the `return` also releases the verb's own owner.
///
/// REQ-CLEAN-0071
#[test]
fn a_for_loop_releases_its_body_owners_on_break_continue_and_return() {
    let source = format!(
        "{PRELUDE}verb walk() -> Int {{ erg outer: Tracker = Tracker {{ id: 100, }}; \
for erg i in 0..6 {{ erg t: Tracker = Tracker {{ id: i, }}; erg b: Buffer = Buffer[1]; \
if i == 1 {{ continue; }} for erg j in 0..3 {{ erg u: Tracker = Tracker {{ id: 10 + j, }}; \
if j == 1 {{ break; }} println(int: 50); }} if i == 2 {{ break; }} }} \
for erg k in 0..4 {{ erg w: Tracker = Tracker {{ id: 20 + k, }}; if k == 1 {{ return 7; }} }} \
return 0; }} verb main() -> Int {{ erg r: Int = walk(); println(int: r); return 5; }}"
    );
    assert_eq!(
        run_on_every_backend(
            "for-exits",
            &source,
            "50\n10\n11\n0\n1\n50\n10\n11\n2\n20\n21\n100\n7\n",
            5
        ),
        BACKENDS_BUILT
    );
}
