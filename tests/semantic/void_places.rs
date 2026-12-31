//! A participant never has the type `Void`, so a program declares no place of that type
//! (ADR-0154): not a parameter, a binding, a field, a constant or the elements of an array.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// The code, the message and the source text of the first error of `source`, or `None` if it is
/// accepted.
fn first_error(source: &str) -> Option<(String, String, String)> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).err().map(|error| {
        let rendered = actus::diagnostics::semantic_diagnostic(&error);
        let span = rendered.span();
        let text = source[span.start..span.end].to_owned();
        (rendered.code().to_owned(), rendered.message().to_owned(), text)
    })
}

/// Asserts that `source` is rejected with `E1141`, at the source text `at`, with a message that
/// starts with `declared`.
fn rejects_place(source: &str, declared: &str, at: &str) {
    let (code, message, text) =
        first_error(source).unwrap_or_else(|| panic!("{source}: must be rejected"));
    assert_eq!((code.as_str(), text.as_str()), ("E1141", at), "{source}: {message}");
    let said = format!("{declared} declared with the type `Void`, which holds nothing; ");
    assert!(message.starts_with(&said), "{source}: {message}");
}

/// REQ-OWN-0122, REQ-DIAG-0034
#[test]
fn no_place_is_declared_with_the_type_void() {
    let main = "verb main() -> Int { return 0; }";
    for role in ["erg", "abs", "ins", "dat"] {
        rejects_place(&format!("verb f({role} v: Void) {{ }} {main}"), "parameter `v` is", "Void");
    }
    for (declaration, declared) in [
        ("extern \"C\" verb f(erg v: Void) -> Int;", "parameter `v` is"),
        ("role R { verb m(abs self: Self, dat v: Void) -> Int; }", "parameter `v` is"),
        ("struct H { v: Void, n: Int, }", "field `v` of `H` is"),
        ("struct H { n: Int, erg v: Void, }", "field `v` of `H` is"),
        ("const K: Void = 1;", "constant `K` is"),
    ] {
        rejects_place(&format!("{declaration} {main}"), declared, "Void");
    }
    for binding in ["erg v: Void = 1;", "erg v: Void = run();", "abs v: Void = ref n;"] {
        let source = format!("verb run() {{ }} verb main() {{ erg n = 1; {binding} }}");
        rejects_place(&source, "binding `v` is", "Void");
    }
}

/// Each element of an array is a place, wherever a program writes the type of the array.
///
/// REQ-OWN-0122, REQ-DIAG-0034
#[test]
fn no_array_that_a_program_writes_has_elements_of_the_type_void() {
    let elements = "the elements of this array are";
    let main = "verb main() -> Int { return 0; }";
    for declaration in [
        "verb f(abs a: Array[Void, 2]) { }",
        "verb f() -> Array[Void, 2] { loop { } }",
        "struct H { a: Array[Void, 2], }",
        "enum E { A(Array[Void, 2]), B, }",
        "verb f(abs a: Option[Array[Array[Void, 2], 3]]) { }",
    ] {
        rejects_place(&format!("{declaration} {main}"), elements, "Void");
    }
    for (statement, at) in [
        ("erg a: Array[Void, 2] = Array[Void, 2]();", "Void"),
        ("erg a = Array[Void, 2]();", "Array[Void, 2]()"),
        ("erg a = Option[Array[Void, 2]].None;", "Void"),
        ("none[Array[Void, 2]]();", "Void"),
    ] {
        let source = format!("verb none[T]() {{ }} verb main() {{ {statement} }}");
        rejects_place(&source, elements, at);
    }
}

/// The rule leaves alone what declares no place of the type `Void`: a result, a payload slot,
/// and a type that has such a part through a type parameter.
///
/// REQ-OWN-0122
#[test]
fn a_void_result_slot_or_type_argument_is_no_declared_place() {
    for source in [
        "verb f() -> Void { } verb main() { f(); }",
        "enum E { Both(Void, Int), Rec { a: Void, b: Int }, } verb main() { erg e = E.Both(1); }",
        "verb f(abs r: Result[Void, Int], abs o: Option[Void]) { } verb main() { }",
        "struct Box[T] { v: T, n: Int, } verb f(abs b: Box[Void]) -> Int { return b.n; } \
verb main() { }",
        "verb cells[T]() -> Array[T, 2] { return Array[T, 2](); } \
verb main() { erg a = cells[Void](); }",
        "enum E[T] { A(Array[T, 2]), B, } \
verb main() -> Int { erg e = E[Void].B; return case abs e { E.A(a) => 1, E.B => 2, }; }",
        "struct H[T] { r: Result[Int, Array[T, 2]], n: Int, } \
verb main() -> Int { erg h = H[Void] { r: Ok(3), n: 7, }; return h.n; }",
    ] {
        assert_eq!(first_error(source), None, "{source}");
    }
}

/// A field of a pack and the storage of a pack are integers, and a field of a `repr(C)` struct
/// has a type that C has: these rules name the declared place themselves.
///
/// REQ-OWN-0122
#[test]
fn a_place_with_a_rule_of_its_own_keeps_the_code_of_that_rule() {
    for (declaration, code, place) in [
        (
            "pack C { erg storage: u32; layout little; fields { erg e: Void at 0; } }",
            "E1071",
            "pack field `e` in `C`",
        ),
        (
            "pack C { erg storage: Void; layout little; fields { erg e: u1 at 0; } }",
            "E1070",
            "pack `C` requires unsigned fixed storage",
        ),
        ("meta repr(C) struct H { v: Void, }", "E1134", "`H`: field `v`"),
    ] {
        let source = format!("{declaration} verb main() {{ }}");
        let (found, message, _) = first_error(&source).expect("the declaration is rejected");
        assert_eq!(found, code, "{source}: {message}");
        assert!(message.contains(place), "{source}: {message}");
    }
}
