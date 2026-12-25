//! Bug #53: type errors point at the type, the type argument or the call's
//! type arguments, not at the start of the statement that holds them.
use actus::diagnostics::render_semantic_error;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

fn rendered_error(source: &str) -> String {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    let error = analyze(&program).expect_err("source must be rejected");
    render_semantic_error(source, &error)
}

#[test]
fn wrong_type_argument_count_in_a_binding_points_at_the_type() {
    let message = rendered_error(
        "struct Box[T] {\n    erg item: T,\n}\n\nverb main() {\n    erg b: Box[Int, Int] = Box[Int] { item: 1 };\n}\n",
    );
    assert!(message.starts_with("error[E1053] at 6:12:"), "{message}");
}

#[test]
fn extra_type_arguments_on_a_call_point_at_the_arguments() {
    let message = rendered_error(
        "verb identity[T](erg item: T) -> T {\n    return item;\n}\n\nverb main() {\n    erg v: Int = 1;\n    erg x = identity[Int, Int](item: v);\n}\n",
    );
    assert!(message.starts_with("error[E1053] at 7:22:"), "{message}");
}

#[test]
fn type_arguments_on_a_verb_without_parameters_point_at_the_arguments() {
    let message = rendered_error(
        "verb identity(erg item: Int) -> Int {\n    return item;\n}\n\nverb main() {\n    erg v: Int = 1;\n    erg x = identity[Int](item: v);\n}\n",
    );
    assert!(message.starts_with("error[E1053] at 7:22:"), "{message}");
}

#[test]
fn a_const_argument_that_is_not_a_number_points_at_the_argument() {
    let message = rendered_error(
        "struct Box[N: Usize] {\n    erg item: Int,\n}\n\nverb main() {\n    erg b: Box[Int] = Box[Int] { item: 1 };\n}\n",
    );
    assert!(message.starts_with("error[E1054] at 6:16:"), "{message}");
}

#[test]
fn a_zero_arena_capacity_in_a_binding_points_at_the_capacity() {
    let message = rendered_error("verb main() {\n    erg arena: Arena[0] = Arena[0]();\n}\n");
    assert!(message.starts_with("error[E1076] at 2:22:"), "{message}");
}

#[test]
fn a_zero_array_capacity_in_a_binding_points_at_the_capacity() {
    let message =
        rendered_error("verb main() {\n    erg values: Array[Int, 0] = Array[Int, 0]();\n}\n");
    assert!(message.starts_with("error[E1083] at 2:28:"), "{message}");
}

#[test]
fn a_dynamic_region_element_in_a_binding_points_at_the_element_type() {
    let message =
        rendered_error("verb main() {\n    erg a: Int = 1;\n    erg r: Region[String] = a;\n}\n");
    assert!(message.starts_with("error[E1088] at 3:19:"), "{message}");
}

#[test]
fn a_valid_generic_binding_is_accepted() {
    let source = "struct Box[T] {\n    erg item: T,\n}\n\nverb main() {\n    erg b: Box[Int] = Box[Int] { item: 1 };\n}\n";
    let (tokens, _) = scan(source);
    let program = parse(tokens).expect("source should parse");
    assert!(analyze(&program).is_ok());
}
