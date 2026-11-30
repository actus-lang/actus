//! Native objects of enum programs, built with `actus build` on every back end
//! that is built in.

use super::cli_objects::{exit_status_of, object_of_valid, on_every_backend};

fn assert_native_object(bytes: &[u8]) {
    object::File::parse(bytes).expect("output should be a native object");
}

#[test]
fn lowers_enum_construction_to_a_native_object() {
    let source = r#"enum Message { Move(Int, Int), } verb main() -> Message { return Message.Move(40, 2); }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_enum_construction_to_a_", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_enum_case_discriminant_switch_to_native_code() {
    let source = r#"enum Color { Red, Green, } verb main(erg color: Color) -> Int { return case color { Color.Red => 1, Color.Green => 2, }; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_enum_case_discriminant_", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_unit_enum_equality_to_native_code() {
    let source = r#"enum State { Ready, Busy, } verb main(erg left: State, erg right: State) -> Bool { return left != right; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_unit_enum_equality_to_n", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_hex_integer_case_patterns_without_defaulting_to_zero() {
    let source =
        r#"verb main(erg value: Int) -> Int { return case value { 0x10 => 1, _ => 0, }; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_hex_integer_case_patter", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_pattern_guard_failure_to_the_next_case_branch() {
    let source = r#"enum Color { Red, Green, } verb main(erg ready: Bool, erg color: Color) -> Int { return case color { Color.Red if ready => 1, _ => 0, }; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_pattern_guard_failure_t", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_case_payload_bindings_to_native_loads() {
    let source = r#"enum Message { Move(Int, Int), } verb main(erg message: Message) -> Int { return case dat message { Message.Move(x, y) => x + y, }; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_case_payload_bindings_t", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_case_block_body_with_return_cleanup_path() {
    let source = r#"enum Message { Move(Int, Int), } verb main(erg message: Message) -> Int { return case dat message { Message.Move(x, y) => { return x + y; }, }; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_case_block_body_with_re", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_mixed_case_body_forms_with_explicit_return_path() {
    let source = r#"verb main(erg value: Int) -> Int { return case value { 0 => 1, _ => { return 2; }, }; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_mixed_case_body_forms_w", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_case_payload_cleanup_without_double_drop() {
    let source = r#"enum Message { Move { payload: Buffer, keep: Buffer, }, } verb main(erg message: Message) -> Int { return case dat message { Message.Move(payload: moved, keep: _) => { drop(moved); return 1; }, }; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_case_payload_cleanup_wi", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_generic_option_case_to_native_code() {
    let source = r#"verb main() -> Int { erg option = Option[Int].Some(42); return case dat option { Option.Some(value) => value, Option.None => 0, }; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_generic_option_case_to_", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_generic_result_case_to_native_code() {
    let source = r#"verb main() -> Int { erg result = Result[Int, String].Ok(42); return case dat result { Result.Ok(value) => value, Result.Err(_) => 0, }; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_generic_result_case_to_", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_owned_generic_result_cases_with_borrowed_and_exclusive_arguments() {
    let source = r#"enum Failure { Failed, } verb produce(erg ready: Bool) -> Result[Buffer, Failure] { if ready { return Result[Buffer, Failure].Ok(Buffer[4]); } return Result[Buffer, Failure].Err(Failure.Failed); } verb dispose(dat result: Result[Buffer, Failure]) -> Int { return case dat result { Result.Ok(payload) => { drop(payload); return 1; }, Result.Err(_) => { return 0; }, }; } verb consume(abs input: Buffer, ins state: Buffer, erg ready: Bool) -> Int { erg first = produce(ready: erg ready); erg second = produce(ready: erg ready); erg first_code = dispose(result: dat first); erg second_code = dispose(result: dat second); return buffer_length(buffer: abs input) + buffer_length(buffer: abs state) as Int + first_code + second_code; } verb main() -> Int { erg input = Buffer[4]; erg state = Buffer[4]; erg ready = true; return consume(input: abs input, state: ins state, ready: erg ready); }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_owned_generic_result_ca", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn emits_deterministic_enum_layout_objects() {
    let source = r#"enum Value { Empty, Count(Int), Text(String), } verb main() -> Value { return Value.Count(42); }"#;
    on_every_backend(|backend| {
        let first = object_of_valid("first", backend, source);
        let second = object_of_valid("second", backend, source);
        assert_eq!(first, second, "on {backend}");
    });
}

#[test]
fn emits_deterministic_generic_result_objects() {
    let source = r#"verb main() -> Int { erg result = Result[Int, String].Ok(42); return case dat result { Result.Ok(value) => value, Result.Err(_) => 0, }; }"#;
    on_every_backend(|backend| {
        let first = object_of_valid("first", backend, source);
        let second = object_of_valid("second", backend, source);
        assert_eq!(first, second, "on {backend}");
        assert_native_object(&first);
    });
}

/// A generic enum specialised with an `abs` type argument, whose value is built
/// from a view of a struct, is passed by value to a verb and read through a
/// case on both back ends. The program runs and its exit status is the result.
const VIEW_SPECIALIZED_ENUM: &str = r#"struct Item { n: Int, }
enum Outcome[T] { Ok(T), Err(Int), }
verb classify(erg value: Outcome[abs Item]) -> Int { return case dat value { Outcome.Ok(item) => item.n, Outcome.Err(code) => code, }; }
verb main() -> Int { MAIN }"#;

/// BUG-0158, REQ-VIEW-0018
#[test]
fn runs_a_generic_enum_specialized_with_an_abs_type_argument() {
    let from_view = VIEW_SPECIALIZED_ENUM.replace(
        "MAIN",
        "erg source = Item { n: 7, }; abs view = ref source; erg value = Outcome[abs Item].Ok(view); return classify(value: erg value);",
    );
    let failed = VIEW_SPECIALIZED_ENUM.replace(
        "MAIN",
        "erg value = Outcome[abs Item].Err(5); return classify(value: erg value);",
    );
    on_every_backend(|backend| {
        assert_eq!(exit_status_of("view-ok", backend, &from_view), Some(7), "on {backend}");
        assert_eq!(exit_status_of("view-err", backend, &failed), Some(5), "on {backend}");
    });
}
