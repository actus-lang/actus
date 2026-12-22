//! A program has a finite number of verbs (ADR-0068): a call of a generic verb
//! makes an instance of it for the types it is given, so a generic verb that
//! calls itself with ever larger types has no end and is rejected with `E1171`.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

/// `Box` and `Pair` hold their type parameters.
const PRELUDE: &str = "struct Box[T] { item: T, } struct Pair[A, B] { a: A, b: B, } ";

/// The code and the message of analysing `verbs` and a `main` that runs `body`; the code is
/// `accepted` for a program that is.
fn outcome(verbs: &str, body: &str) -> (String, String) {
    let source = format!("{PRELUDE}{verbs} verb main() {{ {body} }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    match analyze(&parse(tokens).expect("source should parse")) {
        Ok(_) => ("accepted".to_owned(), String::new()),
        Err(error) => {
            assert!(matches!(error.kind, SemanticErrorKind::EndlessInstances(_)), "{error:?}");
            let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
            (diagnostic.code().to_owned(), diagnostic.message().to_owned())
        }
    }
}

/// A call that holds the type parameter of its verb in a larger type, and that is reached again
/// for that type, is rejected: by the verb itself, through other verbs, in the arm that stops the
/// recursion or not, and whichever of the type parameters grows.
///
/// REQ-TYPE-0037
#[test]
fn a_generic_verb_that_calls_itself_with_ever_larger_types_is_rejected() {
    for (label, verbs, call, named) in [
        (
            "direct",
            "verb f[T](abs n: Int) { if n > 0 { f[Box[T]](n: abs n - 1); } }",
            "f[Int](n: abs 2);",
            "`f` the type `Box[T]`, which holds the type parameter `T`",
        ),
        (
            "else if",
            "verb f[T](abs n: Int) { if n == 0 {} else if n > 1 { f[Box[T]](n: abs n - 1); } }",
            "f[Int](n: abs 2);",
            "`f` the type `Box[T]`",
        ),
        (
            "inferred",
            "verb f[T](dat x: T, abs n: Int) -> Int { if n > 0 { return f(x: dat Box[T] { item: x, }, n: abs n - 1); } return 0; }",
            "f(x: dat 1, n: abs 2);",
            "`f` the type `Box[T]`",
        ),
        (
            "two verbs",
            "verb f[T](abs n: Int) { if n > 0 { g[T](n: abs n - 1); } } verb g[U](abs n: Int) { f[Option[U]](n: abs n); }",
            "f[Int](n: abs 2);",
            "`f` the type `Option[U]`, which holds the type parameter `U`",
        ),
        (
            "turned",
            "verb f[A, B](abs n: Int) { if n > 0 { f[B, Box[A]](n: abs n - 1); } }",
            "f[Int, u8](n: abs 2);",
            "`f` the type `Box[A]`",
        ),
        (
            "held deep",
            "verb f[A, B](abs n: Int) { if n > 0 { f[A, Pair[Int, Option[B]]](n: abs n - 1); } }",
            "f[Int, u8](n: abs 2);",
            "`f` the type `Pair[Int,Option[B]]`",
        ),
        (
            "reached from a method",
            "struct S { n: Int, } role R { verb r(abs self: Self); } perform R for S { verb r(abs self: S) { f[Int](n: abs 2); } } verb f[T](abs n: Int) { f[Box[T]](n: abs n); }",
            "",
            "`f` the type `Box[T]`",
        ),
    ] {
        let (code, message) = outcome(verbs, call);
        assert_eq!(code, "E1171", "{label}");
        assert!(message.starts_with(&format!("this call gives {named}")), "{label}: {message}");
    }
}

/// A program whose instances come to an end is accepted, however many there are: a chain of
/// larger types that does not come back, type parameters that are turned round, a verb that comes
/// back with the type it started with or with one of no parameter, and a verb that nothing calls.
///
/// REQ-TYPE-0037
#[test]
fn a_generic_verb_whose_instances_come_to_an_end_is_accepted() {
    for (label, verbs, call) in [
        (
            "chain",
            "verb f[T](abs n: Int) { g[Box[T]](n: abs n); } verb g[T](abs n: Int) { h[Box[T]](n: abs n); } verb h[T](abs n: Int) {}",
            "f[Int](n: abs 2);",
        ),
        (
            "turned",
            "verb f[A, B, C](abs n: Int) { if n > 0 { f[B, C, A](n: abs n - 1); } }",
            "f[Int, u8, Box[Int]](n: abs 2);",
        ),
        (
            "same",
            "verb f[T](abs n: Int) { if n > 0 { g[T](n: abs n - 1); } } verb g[U](abs n: Int) { f[U](n: abs n); }",
            "f[Box[Int]](n: abs 2);",
        ),
        (
            "no parameter",
            "verb f[T](abs n: Int) { if n > 0 { f[Box[Int]](n: abs n - 1); } }",
            "f[u8](n: abs 2);",
        ),
        (
            "grows and starts again",
            "verb f[A, B](abs n: Int) { if n > 0 { f[Int, Box[A]](n: abs n - 1); } }",
            "f[u8, u16](n: abs 2);",
        ),
        ("not called", "verb f[T](abs n: Int) { f[Box[T]](n: abs n); }", ""),
    ] {
        assert_eq!(outcome(verbs, call).0, "accepted", "{label}");
    }
}
