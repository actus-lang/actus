//! An `if` or `case` value whose branches yield a view is a view itself (ADR-0146 [B7]): its
//! origins are the origins of every branch that yields a view, it is rejected in every owner
//! position like a single view, and an `abs` binding of it freezes every one of those origins
//! until the binding ends. A value with one branch that is a view and another that is a fresh
//! owner may still refer to the buffer, so it is a view as well (bug #201).

use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Owned { erg b: Buffer, } struct Held { abs b: Buffer, } \
verb sub(abs input: Buffer) -> abs Buffer { return input; } ";

const FIRST: &str = "raw_slice(buffer: abs buffer, start: 0, length: 1)";
const SECOND: &str = "raw_slice(buffer: abs other, start: 0, length: 1)";

/// A program whose `main` owns `buffer` and `other`, has a `flag`, and runs `body`, where
/// `FIRST` and `SECOND` stand for views of `buffer` and of `other`.
fn in_main(body: &str) -> String {
    let body = body.replace("FIRST", FIRST).replace("SECOND", SECOND);
    format!(
        "{PRELUDE}verb main() {{ erg buffer = Buffer[4]; erg other = Buffer[4]; \
         erg flag = true; {body} }}"
    )
}

fn assert_each(cases: &[(&str, &str)]) {
    for (body, expected) in cases {
        assert_outcome(body, &in_main(body), expected);
    }
}

/// REQ-VIEW-0094, BUG-0201
#[test]
fn an_erg_binding_of_a_branch_view_is_rejected() {
    assert_each(&[
        ("erg view = if flag { FIRST } else { SECOND }; drop(view);", "E1019"),
        ("erg view = if flag { FIRST } else { Buffer[1] }; drop(view);", "E1019"),
        ("erg view = if flag { Buffer[1] } else { sub(input: abs other) }; drop(view);", "E1019"),
        (
            "abs seen = ref buffer; erg view = if flag { seen } else { Buffer[1] }; drop(view);",
            "E1019",
        ),
        ("erg view = case flag { true => FIRST, false => Buffer[1], }; drop(view);", "E1019"),
        (
            "erg view = if flag { Buffer[1] } else if flag { Buffer[2] } else { FIRST }; drop(view);",
            "E1019",
        ),
    ]);
}

/// REQ-VIEW-0094, BUG-0201
#[test]
fn a_branch_view_is_not_stored_as_an_owner() {
    assert_each(&[
        ("erg kept = Buffer[1]; kept = if flag { FIRST } else { Buffer[2] }; drop(kept);", "E1019"),
        ("erg held = Owned { b: if flag { FIRST } else { Buffer[2] }, }; drop(held);", "E1019"),
    ]);
}

/// REQ-VIEW-0094, BUG-0201
#[test]
fn a_branch_view_is_not_returned_as_an_owned_value() {
    for (label, declaration) in [
        (
            "raw_slice",
            "verb f(abs input: Buffer) -> Buffer { \
             return if true { raw_slice(buffer: abs input, start: 0, length: 1) } \
             else { Buffer[1] }; }",
        ),
        (
            "abs result",
            "verb f(abs input: Buffer) -> Buffer { \
             return if true { Buffer[1] } else { sub(input: abs input) }; }",
        ),
    ] {
        let source = format!("{PRELUDE}{declaration} verb main() {{ }}");
        assert_outcome(label, &source, "E1018");
    }
}

/// REQ-VIEW-0094, REQ-VIEW-0069, BUG-0201
#[test]
fn an_abs_binding_of_a_branch_view_freezes_every_origin() {
    assert_each(&[
        (
            "abs view = ref if flag { FIRST } else { SECOND }; drop(buffer); println(int: view[0]);",
            "E1009",
        ),
        (
            "abs view = ref if flag { FIRST } else { SECOND }; drop(other); println(int: view[0]);",
            "E1009",
        ),
        (
            "abs view = ref if flag { FIRST } else { Buffer[1] }; drop(buffer); println(int: view[0]);",
            "E1009",
        ),
        (
            "abs view = ref case flag { true => FIRST, false => SECOND, }; \
             drop(other); println(int: view[0]);",
            "E1009",
        ),
        (
            "abs view = ref if flag { sub(input: abs buffer) } else { SECOND }; \
             append(handle: ins buffer, byte: 1); println(int: view[0]);",
            "E1016",
        ),
        ("erg held = Held { b: if flag { FIRST } else { SECOND }, }; drop(other);", "E1009"),
    ]);
}

/// REQ-VIEW-0094, REQ-VIEW-0071
#[test]
fn the_origins_of_a_branch_view_thaw_when_its_binding_ends() {
    assert_each(&[
        (
            "{ abs view = ref if flag { FIRST } else { SECOND }; println(int: view[0]); } \
             drop(buffer); drop(other);",
            "accepted",
        ),
        (
            "{ abs view = ref if flag { FIRST } else { Buffer[1] }; println(int: view[0]); } \
             append(handle: ins buffer, byte: 1);",
            "accepted",
        ),
    ]);
}

/// REQ-VIEW-0094
#[test]
fn a_branch_value_without_a_view_is_unchanged() {
    assert_each(&[
        ("erg view = if flag { Buffer[1] } else { Buffer[2] }; drop(view);", "accepted"),
        (
            "erg count = 3; erg value = if flag { count } else { 1 }; println(int: value);",
            "accepted",
        ),
    ]);
    let scalar = format!(
        "{PRELUDE}verb pick(abs count: Int, abs flag: Bool) -> Int {{ \
         erg value = if flag {{ count }} else {{ 1 }}; return value; }} verb main() {{ }}"
    );
    assert_outcome("abs scalar", &scalar, "accepted");
}
