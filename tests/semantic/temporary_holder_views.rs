//! A view held by a temporary ends when the temporary ends (ADR-0046 2.3, bug #101). A struct
//! literal or an enum constructor that holds an `abs` view, or a call result that can hold one,
//! and that no binding, field or element receives, is handed to a call with `dat` or `erg`, or
//! discarded by its statement. Before the fix the source it observed stayed frozen until the end
//! of the block, although no participant observed it after the call or the statement.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "struct V { abs b: Buffer, } struct V2 { abs b: Buffer, erg c: Buffer, } \
enum S { Held(abs Buffer), Empty, } struct O { erg v: Option[V], } \
verb len(dat v: V) -> Int { return buffer_length(buffer: abs v.b); } \
verb count(dat s: S) -> Int { return case s { S.Held(b) => buffer_length(buffer: abs b), \
S.Empty => 0, }; } \
verb wrap(abs b: Buffer) -> V { return V { b: b, }; } \
verb grow(ins b: Buffer) -> Int { append(ins b, 1u8); return buffer_length(buffer: abs b); } \
verb both(dat v: V, ins x: Buffer) -> Int { append(ins x, 1u8); return buffer_length(buffer: abs v.b); } ";

/// The code of analysing `body` in `main`, or `accepted`.
fn outcome(body: &str) -> String {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{ erg a = Buffer[4]; erg c = true; {body} return 0; }}"
    );
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    match analyze(&parse(tokens).expect("source should parse")) {
        Ok(_) => "accepted".to_owned(),
        Err(error) => actus::diagnostics::semantic_diagnostic(&error).code().to_owned(),
    }
}

/// The view of a temporary holder ends after the call that takes the holder with `dat`, or at
/// the end of the statement that discards it, so the owner it observed can change after it.
///
/// REQ-VIEW-0099, REQ-VIEW-0020, REQ-VIEW-0023, BUG-0101
#[test]
fn the_view_of_a_temporary_ends_with_the_temporary() {
    for (label, body) in [
        ("dat literal", "println(int: len(v: dat V { b: a, })); append(ins a, 1u8);"),
        ("drop after", "erg n = len(v: dat V { b: a, }); drop(a); println(int: n);"),
        ("discarded literal", "V { b: a, }; append(ins a, 1u8);"),
        ("enum payload", "println(int: count(s: dat S.Held(a))); append(ins a, 1u8);"),
        ("call result", "println(int: len(v: dat wrap(b: abs a))); append(ins a, 1u8);"),
        (
            "loop body",
            "for erg i in 0 .. 3 { println(int: len(v: dat V { b: a, })); append(ins a, 1u8); }",
        ),
        ("if condition", "if len(v: dat V { b: a, }) > 0 { append(ins a, 1u8); }"),
        ("same statement", "println(int: len(v: dat V { b: a, }) + grow(b: ins a));"),
    ] {
        assert_eq!(outcome(body), "accepted", "{label}");
    }
}

/// A view that a binding, a field or an element receives, or that is still live in the same
/// call, keeps its source frozen, and so does a holder binding that is handed on.
///
/// REQ-VIEW-0099, REQ-VIEW-0023, REQ-VIEW-0020, REQ-VIEW-0011, BUG-0101
#[test]
fn a_view_that_a_holder_receives_keeps_its_source_frozen() {
    for (label, body, code) in [
        (
            "binding",
            "erg h = V { b: a, }; append(ins a, 1u8); println(int: len(v: dat h));",
            "E1016",
        ),
        (
            "field",
            "erg o = O { v: Option[V].None, }; o.v = Option[V].Some(V { b: a, }); append(ins a, 1u8);",
            "E1016",
        ),
        ("call result binding", "erg h = wrap(b: abs a); append(ins a, 1u8);", "E1016"),
        ("same call", "println(int: both(v: dat V { b: a, }, x: ins a));", "E1016"),
        ("same literal", "erg h = V2 { b: a, c: a, };", "E1011"),
        (
            "moved holder",
            "erg h = V { b: a, }; println(int: len(v: dat h)); append(ins a, 1u8);",
            "E1016",
        ),
        (
            "outer binding",
            "erg d = Buffer[1]; erg h = V { b: d, }; if c { h = V { b: a, }; } append(ins a, 1u8);",
            "E1016",
        ),
    ] {
        assert_eq!(outcome(body), code, "{label}");
    }
}

/// An action of the language that gives a number, like `append`, ends the views of the temporaries
/// in its arguments as a verb that gives a number does. The storage of `raw_slice` is still
/// observed after the action.
///
/// REQ-VIEW-0099
#[test]
fn the_number_that_an_action_of_the_language_gives_keeps_no_view() {
    for (body, expected) in [
        ("erg n = append(ins d, wrap(b: abs a).b[0]); a[0] = 1u8;", "accepted"),
        ("erg n = 0; n = append(ins d, wrap(b: abs a).b[0]); a[0] = 1u8;", "accepted"),
        ("erg n = append(ins d, wrap(b: abs a).b[0]) + 1; a[0] = 1u8;", "accepted"),
        ("erg h = wrap(b: abs a); erg n = append(ins d, h.b[0]); a[0] = 1u8;", "E1011"),
        ("abs s = ref raw_slice(buffer: abs a, start: 0, length: 1); a[0] = 1u8;", "E1011"),
    ] {
        assert_eq!(outcome(&format!("erg d = Buffer[1]; {body}")), expected, "{body}");
    }
}

/// A number that is read through a view is a value: once it is read, the temporary that held the
/// view has ended, and nothing observes the source. A part that is no scalar is still observed.
///
/// REQ-VIEW-0099
/// GitHub issue #369
#[test]
fn a_number_read_through_a_view_holds_no_view() {
    for (body, expected) in [
        ("erg n = wrap(b: abs a).b[0]; a[0] = 1u8;", "accepted"),
        ("erg n = V { b: a, }.b[0]; append(ins a, n);", "accepted"),
        ("erg n = 0u8; n = wrap(b: abs a).b[0]; a[0] = n;", "accepted"),
        ("erg k = Buffer[wrap(b: abs a).b[0] as Int]; drop(a);", "accepted"),
        ("if wrap(b: abs a).b[0] == 0u8 { a[0] = 1u8; }", "accepted"),
        ("erg n = wrap(b: abs a).b[grow(b: ins a)];", "E1016"),
        ("erg h = wrap(b: abs a); erg n = h.b[0]; a[0] = 1u8;", "E1011"),
        ("abs s = ref wrap(b: abs a).b; erg n = s[0]; a[0] = 1u8;", "E1011"),
        ("erg h = V2 { b: a, c: Buffer[wrap(b: abs a).b[0] as Int], }; a[0] = 1u8;", "E1011"),
    ] {
        assert_eq!(outcome(body), expected, "{body}");
    }
}
