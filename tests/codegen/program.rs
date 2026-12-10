//! Native objects of ordinary programs, built with `actus build` on every
//! back end that is built in.

use super::cli_objects::{object_of, object_of_valid, on_every_backend, project_object_of};

fn assert_native_object(bytes: &[u8]) {
    object::File::parse(bytes).expect("output should be a native object");
}

#[test]
fn lowers_an_integer_returning_verb_to_a_native_object() {
    let source = r#"verb main() -> Int { erg answer = 40; return answer + 2; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_an_integer_returning_ve", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_struct_method_calls_to_a_native_object() {
    let source = r#"struct Point { x: Int, } verb read(abs self: Point) -> Int { return self.x; } verb main() -> Int { erg source = Point { x: 7, }; abs point = ref source; return read(self: abs point); }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_struct_method_calls_to_", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_integer_function_calls_to_a_native_object() {
    let source = r#"verb main() -> Int { erg left = 40; erg right = 2; return add(right: right, left: left); } verb add(erg left: Int, erg right: Int) -> Int { return left + right; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_integer_function_calls_", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn uses_the_configured_entry_verb_when_it_is_not_first() {
    let source = r#"verb helper() -> Int { return 1; } verb main() -> Int { return helper(); }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("uses_the_configured_entry_verb", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_unary_and_grouped_integer_expressions() {
    let source = r#"verb main() -> Int { return -(2 + 3) * 4; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_unary_and_grouped_integ", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_loop_continue_to_a_native_object() {
    let source = r#"verb main() -> Int { loop { continue; } return 42; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_loop_continue_to_a_nati", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_multiple_loop_carried_bindings_to_a_native_object() {
    let source = r#"verb main() -> Int { erg left = 0; erg right = 0; loop { left = 1; right = 2; break; } return left + right; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_multiple_loop_carried_b", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_scalar_borrow_roles_to_a_native_object() {
    let source = r#"verb main() -> Int { erg value = 42; abs view = ref value; return inspect(view); } verb inspect(abs view: Int) -> Int { return view + 0; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_scalar_borrow_roles_to_", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_scalar_move_roles_to_a_native_object() {
    let source = r#"verb main() -> Int { erg value = 41; return consume(value: value); } verb consume(dat value: Int) -> Int { return value + 1; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("lowers_scalar_move_roles_to_a_", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn codegen_accepts_buffer_allocation_and_explicit_drop() {
    let source =
        r#"verb main() -> Int { erg buffer: Buffer = Buffer[4]; drop(buffer); return 42; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("codegen_accepts_buffer_allocat", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn codegen_accepts_buffer_append_calls() {
    let source = r#"verb main() -> Int { erg buffer: Buffer = Buffer[4]; append(ins buffer, 42); drop(buffer); return 42; }"#;
    on_every_backend(|backend| {
        let object = object_of_valid("codegen_accepts_buffer_append_", backend, source);
        assert_native_object(&object);
    });
}

#[test]
fn lowers_integer_parameters_to_a_native_object() {
    let source = r#"verb add(erg left: Int, erg right: Int) -> Int { return left + right; }"#;
    on_every_backend(|backend| {
        let object = project_object_of("integer-parameters", backend, ("add", ""), source)
            .unwrap_or_else(|diagnostics| panic!("on {backend}: {diagnostics}"));
        assert_native_object(&object);
    });
}

#[test]
fn emits_deterministic_struct_method_objects() {
    let source = r#"struct Point { x: Int, y: Int, } verb sum(abs self: Point) -> Int { return self.x + self.y; } verb main() -> Int { erg source = Point { x: 7, y: 5, }; abs point = ref source; return sum(self: abs point); }"#;
    on_every_backend(|backend| {
        let first = object_of_valid("first", backend, source);
        let second = object_of_valid("second", backend, source);
        assert_eq!(first, second, "on {backend}");
    });
}

#[test]
fn emits_deterministic_nested_generic_instances() {
    let source = r#"struct Box[T] { item: T, } struct Pair[T] { item: T, } verb main() -> Int { erg pair = Pair[Box[Int]] { item: Box[Int] { item: 42, }, }; return pair.item.item; }"#;
    on_every_backend(|backend| {
        let first = object_of_valid("first", backend, source);
        let second = object_of_valid("second", backend, source);
        assert_eq!(first, second, "on {backend}");
    });
}

#[test]
fn emits_identical_objects_for_identical_programs() {
    let source = r#"verb main() -> Int { erg answer = 40; return answer + 2; }"#;
    on_every_backend(|backend| {
        let first = object_of_valid("first", backend, source);
        let second = object_of_valid("second", backend, source);
        assert_eq!(first, second, "on {backend}");
    });
}

#[test]
fn codegen_rejects_semantically_invalid_programs() {
    let source = r#"verb main() -> Int { erg value = make(); drop(value); inspect(value); }"#;
    on_every_backend(|backend| {
        let diagnostics = object_of("codegen_rejects_semantically_i", backend, source)
            .expect_err("the program must be rejected");
        assert!(diagnostics.contains("E1069"), "on {backend}: {diagnostics}");
    });
}

#[test]
fn semantic_analysis_rejects_unknown_return_types() {
    let source = r#"verb main() -> Vector { return 42; }"#;
    on_every_backend(|backend| {
        let diagnostics = object_of("semantic_analysis_rejects_unkn", backend, source)
            .expect_err("the program must be rejected");
        assert!(diagnostics.contains("E1023"), "on {backend}: {diagnostics}");
    });
}

#[test]
fn semantic_analysis_rejects_unknown_parameter_types() {
    let source = r#"verb main(erg buffer: Vector) -> Int { return 42; }"#;
    on_every_backend(|backend| {
        let diagnostics = object_of("semantic_analysis_rejects_unkn", backend, source)
            .expect_err("the program must be rejected");
        assert!(diagnostics.contains("E1023"), "on {backend}: {diagnostics}");
    });
}

#[test]
fn semantic_analysis_rejects_integer_literals_outside_the_int_range() {
    let source = r#"verb main() -> Int { return 2147483648; }"#;
    on_every_backend(|backend| {
        let diagnostics = object_of("semantic_analysis_rejects_inte", backend, source)
            .expect_err("the program must be rejected");
        assert!(diagnostics.contains("E1068"), "on {backend}: {diagnostics}");
    });
}
