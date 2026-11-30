//! Reading a field of an `abs` view held in an enum payload (BUG-0158). The
//! payload stores the address of the viewed value (ADR-0046 2.3), so a `case`
//! arm that binds it must read the viewed value, not the bytes of the payload.
//! Each program is built and run on every back end that is built in.
#![cfg(unix)]

#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use cli_objects::{exit_status_of, on_every_backend};

/// Runs `source` on every back end that is built in and checks the exit code.
fn assert_exit_code(label: &str, source: &str, expected: i32) {
    on_every_backend(|backend| {
        assert_eq!(exit_status_of(label, backend, source), Some(expected), "{label} on {backend}");
    });
}

const ITEM_OUTCOME: &str = "struct Item { n: Int, }
enum Outcome { Ok(abs Item), Err(Int), }
";

/// BUG-0158, REQ-VIEW-0018
#[test]
fn a_view_payload_field_is_read_through_a_case_abs() {
    assert_exit_code(
        "case-abs",
        &format!(
            "{ITEM_OUTCOME}verb main() -> Int {{
    erg source = Item {{ n: 7, }};
    abs view = ref source;
    erg value = Outcome.Ok(view);
    return case abs value {{ Outcome.Ok(item) => item.n, Outcome.Err(code) => code, }};
}}"
        ),
        7,
    );
}

/// BUG-0158, REQ-VIEW-0018
#[test]
fn a_view_payload_field_is_read_through_a_case_dat() {
    assert_exit_code(
        "case-dat",
        &format!(
            "{ITEM_OUTCOME}verb main() -> Int {{
    erg source = Item {{ n: 8, }};
    abs view = ref source;
    erg value = Outcome.Ok(view);
    return case dat value {{ Outcome.Ok(item) => item.n, Outcome.Err(code) => code, }};
}}"
        ),
        8,
    );
}

/// BUG-0158, REQ-VIEW-0018
#[test]
fn a_view_payload_is_passed_to_an_abs_parameter() {
    assert_exit_code(
        "abs-parameter",
        &format!(
            "{ITEM_OUTCOME}verb read(abs item: Item) -> Int {{ return item.n; }}
verb main() -> Int {{
    erg source = Item {{ n: 9, }};
    abs view = ref source;
    erg value = Outcome.Ok(view);
    return case abs value {{ Outcome.Ok(item) => read(item: abs item), Outcome.Err(code) => code, }};
}}"
        ),
        9,
    );
}

/// BUG-0158, REQ-VIEW-0018
#[test]
fn a_nested_field_of_a_view_payload_is_read() {
    assert_exit_code(
        "nested",
        "struct Inner { n: Int, }
struct Item { tag: Int, inner: Inner, }
enum Outcome { Ok(abs Item), Err(Int), }
verb main() -> Int {
    erg source = Item { tag: 1, inner: Inner { n: 10, }, };
    abs view = ref source;
    erg value = Outcome.Ok(view);
    return case abs value { Outcome.Ok(item) => item.inner.n, Outcome.Err(code) => code, };
}",
        10,
    );
}

/// BUG-0158, REQ-VIEW-0018
#[test]
fn a_field_of_a_view_payload_of_a_generic_enum_is_read() {
    assert_exit_code(
        "generic",
        "struct Item { n: Int, }
enum Outcome[T] { Ok(T), Err(Int), }
verb main() -> Int {
    erg source = Item { n: 11, };
    abs view = ref source;
    erg value = Outcome[abs Item].Ok(view);
    return case abs value { Outcome.Ok(item) => item.n, Outcome.Err(code) => code, };
}",
        11,
    );
}

/// BUG-0158, REQ-VIEW-0018
#[test]
fn a_field_of_a_view_held_by_an_option_is_read() {
    assert_exit_code(
        "option",
        "struct Item { n: Int, }
verb main() -> Int {
    erg source = Item { n: 12, };
    abs view = ref source;
    erg value = Option[abs Item].Some(view);
    return case abs value { Option.Some(item) => item.n, Option.None => 0, };
}",
        12,
    );
}

/// BUG-0158, REQ-VIEW-0018
#[test]
fn a_field_of_a_view_held_by_a_result_is_read() {
    assert_exit_code(
        "result",
        "struct Item { n: Int, }
verb main() -> Int {
    erg source = Item { n: 13, };
    abs view = ref source;
    erg value = Result[abs Item, Int].Ok(view);
    return case abs value { Result.Ok(item) => item.n, Result.Err(code) => code, };
}",
        13,
    );
}

/// BUG-0158, REQ-VIEW-0018
#[test]
fn a_view_of_a_struct_field_is_read_through_a_payload() {
    assert_exit_code(
        "struct-field",
        "struct Item { n: Int, }
struct Holder { first: Int, item: Item, }
enum Outcome { Ok(abs Item), Err(Int), }
verb main() -> Int {
    erg holder = Holder { first: 1, item: Item { n: 14, }, };
    abs view = ref holder.item;
    erg value = Outcome.Ok(view);
    return case abs value { Outcome.Ok(item) => item.n, Outcome.Err(code) => code, };
}",
        14,
    );
}

/// BUG-0158, REQ-VIEW-0018
#[test]
fn the_error_variant_of_a_view_payload_enum_is_still_read() {
    assert_exit_code(
        "error-variant",
        &format!(
            "{ITEM_OUTCOME}verb main() -> Int {{
    erg value = Outcome.Err(15);
    return case abs value {{ Outcome.Ok(item) => item.n, Outcome.Err(code) => code, }};
}}"
        ),
        15,
    );
}
