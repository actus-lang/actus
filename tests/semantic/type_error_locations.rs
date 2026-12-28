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

/// A type that an argument writes is judged with the argument, after the call has named its verb:
/// what the call gives for its type parameters is no accepted type yet. The fault is the one of
/// the type. It stands at the type, or at the call that would give it to a type parameter.
/// REQ-TYPE-0052, REQ-VIEW-0108
#[test]
fn a_wrong_type_in_an_argument_of_a_generic_verb_is_the_fault_of_the_type() {
    const DECLARATIONS: &str = "struct N[T] { erg b: T, k: Int, }\n\
         struct C { k: Int, }\n\
         role Keep { verb keep(abs self: Self) -> Int; }\n\
         verb id[T](dat x: T) -> T { return x; }\n\
         verb zero[T](dat x: T) -> Int { erg z = Array[T, 2](); return 1; }\n";
    let bodies = [
        "verb main() { erg r = CALL; }",
        "verb outer[T](dat t: T) { erg r = CALL; } verb main() { outer(t: 1); }",
        "perform Keep for C { verb keep(abs self: C) -> Int { erg r = CALL; return 1; } } \
         verb main() { }",
    ];
    // Each call, how far the fault stands behind its start, and the number of type arguments.
    for (call, place, found) in [
        ("id(x: Array[N, 3]())", 6, 0),
        ("id(x: dat Array[N[Int, Int], 3]())", 10, 2),
        ("zero(x: Array[N, 3]())", 8, 0),
        ("id(x: id(x: Array[N, 3]()))", 6, 0),
        ("id(x: N { b: 2, k: 3, })", 0, 0),
        ("id(x: dat N[Int, Int] { b: 2, k: 3, })", 0, 2),
        ("zero(x: N { b: 2, k: 3, })", 0, 0),
        ("id(x: id(x: N[Int, Int] { b: 2, k: 3, }))", 0, 2),
    ] {
        for body in bodies {
            let column = body.find("CALL").expect("each body makes the call") + 1 + place;
            let line = body.replace("CALL", call);
            let message = rendered_error(&format!("{DECLARATIONS}{line}"));
            let expected = format!(
                "error[E1053] at 6:{column}: wrong number of type arguments for `N`: \
                 expected 1, found {found}"
            );
            assert!(message.starts_with(&expected), "{line}: {message}");
        }
    }
}
