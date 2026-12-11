//! A field read of a value that no binding holds, such as a call result or a
//! struct literal (`wrap(b: dat buf).n`, `W { b: buf, n: 3, }.n`), takes part
//! in the action like any other value: the call or the literal moves what it
//! receives, its names must exist and its roles must fit (bug #252). Before
//! the fix the object of the read was never analysed, so `buf` stayed usable
//! after it had been handed over and was released twice.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

const PRELUDE: &str = "struct W { erg b: Buffer, n: Int, } \
verb wrap(dat b: Buffer) -> W { return W { b: b, n: 3, }; } \
verb length(abs b: Buffer) -> Int { return buffer_length(buffer: abs b); } ";

fn analyze_main(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let source = format!("{PRELUDE}verb main() -> Int {{ erg buf = Buffer[4]; {body} return 0; }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse")).map_err(|error| error.kind)
}

/// The call or literal whose field is read moves its `dat` and `erg` sources, so a later use of
/// the source is a use after move.
///
/// REQ-OWN-0006, REQ-COPY-0002, REQ-OWN-0039, BUG-0252
#[test]
fn the_object_of_a_field_read_moves_what_it_receives() {
    for (label, body) in [
        ("call", "erg n = wrap(b: dat buf).n; erg m = length(b: abs buf);"),
        ("literal", "erg n = W { b: buf, n: 3, }.n; erg m = length(b: abs buf);"),
        ("nested call", "erg n = wrap(b: dat buf).b; erg m = length(b: abs buf);"),
        ("literal argument", "println(int: W { b: buf, n: 3, }.n); drop(buf);"),
    ] {
        let error = analyze_main(body).expect_err(label);
        assert!(
            matches!(&error, SemanticErrorKind::UseAfterMove { name } if name == "buf"),
            "{label}: {error:?}"
        );
    }
}

/// The names and roles of the object are checked: an undeclared name and a role the callee does
/// not take are rejected.
///
/// REQ-OWN-0006, BUG-0252
#[test]
fn the_object_of_a_field_read_is_checked_like_any_value() {
    let error = analyze_main("erg n = W { b: nothing_here, n: 3, }.n;").expect_err("undeclared");
    assert!(
        matches!(&error, SemanticErrorKind::UndeclaredIdentifier { name } if name == "nothing_here"),
        "{error:?}"
    );
    let error = analyze_main("erg n = wrap(b: abs buf).n;").expect_err("wrong role");
    assert!(!matches!(error, SemanticErrorKind::UseAfterMove { .. }), "{error:?}");
}

/// A field read of a call or literal that takes a fresh value, or that is the last use of its
/// source, stays accepted.
///
/// REQ-CLEAN-0040, BUG-0252
#[test]
fn a_field_read_of_a_fresh_object_is_accepted() {
    for (label, body) in [
        ("call", "erg n = wrap(b: dat buf).n; println(int: n);"),
        ("literal", "erg n = W { b: buf, n: 3, }.n; println(int: n);"),
        ("fresh literal", "erg n = W { b: Buffer[2], n: 3, }.n; drop(buf);"),
        ("two reads", "erg n = wrap(b: dat buf).n + W { b: Buffer[2], n: 1, }.n;"),
    ] {
        analyze_main(body).unwrap_or_else(|error| panic!("{label}: {error:?}"));
    }
}

/// The type that a field is expected to have says nothing about the value it
/// is read from, such as a `case` in parentheses.
///
/// REQ-OWN-0006
#[test]
fn a_field_is_read_from_a_conditional_value_where_its_type_is_expected() {
    let source = "struct Node { id: Int, } struct Pair { a: Node, n: Int, } struct Held { node: Node, } \
verb pair() -> Pair { return Pair { a: Node { id: 1, }, n: 2, }; } \
verb main() -> Int { erg k = 1; \
erg first = Held { node: (case k { 1 => pair(), _ => pair(), }).a, }; \
erg second: Node = (if k == 1 { pair() } else { pair() }).a; \
return first.node.id + second.id; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse")).expect("the read starts at a `Pair`");
}
