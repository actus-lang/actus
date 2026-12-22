//! Bugs #52, #55 and #60: the generic-inference, arena and volatile-target
//! diagnostics name the real verb, binding and type.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// The code and message of the one error `source` produces.
fn semantic_error(source: &str) -> (String, String) {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    let error = analyze(&program).expect_err("source must be rejected");
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    (diagnostic.code().to_owned(), diagnostic.message().to_owned())
}

#[test]
fn an_uninferable_type_parameter_asks_for_an_explicit_argument() {
    let (code, message) =
        semantic_error("verb make[T]() -> Int { return 1; } verb main() -> Int { return make(); }");
    assert_eq!(code, "E1052");
    assert_eq!(message, "type parameter `T` of `make` cannot be inferred; write `make[Int]()`");
}

#[test]
fn the_suggested_call_names_every_parameter_of_the_verb() {
    let (code, message) = semantic_error(
        "verb pair[A, B](abs x: A) -> Int { return 1; } verb main() -> Int { erg n: Int = 1; return pair(abs n); }",
    );
    assert_eq!(code, "E1052");
    assert_eq!(
        message,
        "type parameter `B` of `pair` cannot be inferred; write `pair[Int, Int](...)`"
    );
}

#[test]
fn an_undeclared_type_parameter_keeps_its_own_message() {
    let (code, message) = semantic_error("struct Box[T] { erg item: U, } verb main() { }");
    assert_eq!(code, "E1052");
    assert_eq!(message, "undeclared generic type parameter `U`");
}

#[test]
fn a_cross_arena_value_names_its_binding() {
    let (code, message) = semantic_error(
        "struct Node { value: Int, } verb main() { erg first: Arena[64] = Arena[64](); erg second: Arena[64] = Arena[64](); erg a = place(arena: ins first, value: Node { value: 1, }); erg b = place(arena: ins second, value: a); }",
    );
    assert_eq!(code, "E1078");
    assert_eq!(message, "value `a` belongs to a different arena provenance");
}

#[test]
fn a_volatile_address_target_without_meta_volatile_names_the_target() {
    let (code, message) = semantic_error(
        "meta repr(C) struct Registers { status: u32, } verb inspect(abs address: VolatileAddress[Registers]) -> Int { return 0; }",
    );
    assert_eq!(code, "E1134");
    assert_eq!(
        message,
        "`Registers` cannot be the target of `VolatileAddress`; declare it `meta volatile`"
    );
}

#[test]
fn a_writable_volatile_address_names_its_own_type() {
    let (_, message) = semantic_error(
        "meta repr(C) struct Registers { status: u32, } verb inspect(ins address: VolatileWriteAddress[Registers]) -> Int { return 0; }",
    );
    assert_eq!(
        message,
        "`Registers` cannot be the target of `VolatileWriteAddress`; declare it `meta volatile`"
    );
}

#[test]
fn a_repr_c_fault_keeps_the_declaration_wording() {
    let (code, message) =
        semantic_error("meta repr(C) struct Header[N: Usize] { tag: u8, } verb main() { }");
    assert_eq!(code, "E1134");
    assert!(message.starts_with("invalid `repr(C)` declaration `Header`"), "{message}");
}

/// A type of the language has the identity of a builtin by whichever of its names a program
/// writes it, and the fault names the type by that identity. `u7`, `Map`, `Void`,
/// `SerializationError` and `Region` were printed as names that no declaration has
/// (`unknown::u7`).
///
/// REQ-CG-0049
#[test]
fn a_repr_c_fault_names_a_type_of_the_language_by_its_builtin_identity() {
    for (field, reason) in [
        ("u7", "uses unsupported C ABI type `builtin::u7`"),
        ("Map", "uses unsupported C ABI type `builtin::Map`"),
        ("Void", "uses unsupported C ABI type `builtin::Void`"),
        ("Region[u8]", "uses unsupported C ABI type `builtin::Region[builtin::u8]`"),
        (
            "SerializationError",
            "uses `builtin::SerializationError` without a concrete repr(C) contract",
        ),
    ] {
        let (code, message) =
            semantic_error(&format!("meta repr(C) struct P {{ x: {field}, }} verb main() {{ }}"));
        assert_eq!(code, "E1134", "{field}");
        assert_eq!(message, format!("invalid `repr(C)` declaration `P`: field `x` {reason}"));
    }
}
