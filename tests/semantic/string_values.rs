//! A `String` is a value (ADR-0156): a read copies the address of its text, so nobody owns it,
//! nobody observes it, and no read takes it out of its place.
use crate::explicit_receiver_parity::{assert_outcome, outcome};
use actus::diagnostics::semantic_diagnostic;

/// A verb that observes `seen`, `note` and `row`, and owns `own`, `mine` and `cells`.
fn body(statements: &str) -> String {
    format!(
        "struct Note {{ erg title: String, n: Int, }} enum Word {{ One(String), None, }} \
         verb observe(abs t: String) {{ }} verb own(erg t: String) {{ }} \
         verb take(dat t: String) {{ }} verb lend(ins t: String, abs old: String) {{ }} \
         verb go(abs seen: String, abs note: Note, abs row: Array[String, 2], erg k: Int, \
         dat mine: Note, ins cells: Array[String, 2]) -> String {{ \
         erg own = \"own\"; {statements} return \"end\"; }} verb main() {{ }}"
    )
}

/// Every place that holds a `String`, whoever owns what it is a part of.
const PLACES: [&str; 6] = ["seen", "own", "note.title", "mine.title", "row[0]", "cells[1]"];

/// REQ-COPY-0034
/// GitHub issue #337
#[test]
fn a_read_leaves_the_string_where_it_is() {
    for place in PLACES {
        for read in [
            "erg x = @;",
            "erg x = \"a\"; x = @;",
            "erg x = Note { title: @, n: 1, };",
            "erg x = Note { title: \"a\", n: 1, }; x.title = @;",
            "erg x = Word.One(@);",
            "erg x = Array[String, 2](); x[0] = @;",
            "erg x = if k == 1 { @ } else { \"a\" };",
            "erg x = case k { 1 => \"a\", _ => @, };",
            "erg x = Option[String].Some(@); drop(x);",
            "observe(t: @);",
            "own(t: @);",
            "take(t: @);",
            "take(t: abs @);",
            "if k == 1 { return @; }",
            "for erg i in 0..3 { take(t: dat @); }",
        ] {
            let read = read.replace('@', place);
            let again = format!("{read} observe(t: {place});");
            assert_outcome(&again, &body(&again), "accepted");
        }
    }
}

/// What lends the place of a `String` is still written, and a view of the place keeps it frozen.
/// REQ-COPY-0034, REQ-COPY-0029
#[test]
fn a_string_is_lent_by_a_written_role() {
    for (statements, expected) in [
        ("lend(t: ins own, old: own);", "accepted"),
        ("lend(t: own, old: own);", "E1016"),
        ("take(t: ins own);", "E1016"),
        ("lend(t: ins seen, old: own);", "E1016"),
        ("abs v = ref own; own = \"b\"; observe(t: v);", "E1011"),
        ("drop(own); observe(t: own);", "E1006"),
    ] {
        assert_outcome(statements, &body(statements), expected);
    }
}

/// REQ-COPY-0035
#[test]
fn a_string_is_a_copy_type() {
    for place in PLACES {
        let statements = format!("erg x = copy(value: abs {place}); erg y = copy(value: {place});");
        assert_outcome(&statements, &body(&statements), "accepted");
    }
    for declaration in [
        "meta copy struct Title { erg text: String, n: Int, }",
        "meta copy struct Titles { texts: Array[String, 2], }",
        "meta copy enum Name { Given(String), Unknown, }",
    ] {
        assert_outcome(declaration, &format!("{declaration} verb main() {{ }}"), "accepted");
    }
}

fn message(source: &str) -> (String, String) {
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    let program = actus::parser::parse(tokens).expect("the source parses");
    let fault = semantic_diagnostic(&actus::semantic::analyze(&program).expect_err(source));
    (fault.code().to_owned(), fault.message().to_owned())
}

/// REQ-VIEW-0128
#[test]
fn nothing_views_a_string() {
    for (declarations, words) in [
        (
            "struct Title { abs text: String, }",
            "field `text` of `Title` is an `abs` view of the type `String`; a `String` is copied",
        ),
        (
            "verb f(abs o: Option[abs String]) { }",
            "`abs String` is not a view: a `String` is a value (ADR-0156); write `String`",
        ),
        ("enum Word { One(abs String), }", "`abs String` is not a view"),
        (
            "struct Seen[T] { abs v: T, } verb f(abs s: Seen[String]) { }",
            "`Seen` holds `abs T`, but `T` is `String`; a `String` is a value, not a view",
        ),
        (
            "struct Seen[T] { abs v: T, n: Int, } \
             verb see[T](abs a: T) -> Int { erg s = Seen[T] { v: a, n: 1, }; return s.n; } \
             verb g() -> Int { return see(a: \"a\"); }",
            "`Seen` holds `abs T`, but `T` is `String`; a `String` is a value, not a view",
        ),
        (
            "role Show { verb show(abs self: Self) -> Int; } \
             perform Show for String { verb show(abs self: String) -> Int { return 1; } } \
             verb look(abs item: dynamic Show) { } verb g() { look(item: abs \"a\"); }",
            "no dynamic object stands for `String`: a `String` is a value, not a participant",
        ),
    ] {
        let (code, found) = message(&format!("{declarations} verb main() {{ }}"));
        assert_eq!(code, "E1147", "{declarations}: {found}");
        assert!(found.contains(words), "{declarations}: {found}");
    }
}

/// REQ-VIEW-0129, REQ-VIEW-0060
#[test]
fn a_returned_view_comes_from_the_one_participant_beside_any_value() {
    for (value, expected) in [
        ("Int", "accepted"),
        ("u8", "accepted"),
        ("i64", "accepted"),
        ("Usize", "accepted"),
        ("f32", "accepted"),
        ("Bool", "accepted"),
        ("String", "accepted"),
        ("Buffer", "E1066"),
        ("Page", "E1066"),
    ] {
        let source = format!(
            "struct Page {{ n: Int, }} \
             verb pick(abs v: {value}, abs page: Page) -> abs Page {{ return page; }} \
             verb main() {{ }}"
        );
        assert_outcome(value, &source, expected);
    }
}

/// REQ-TYPE-0104, REQ-TYPE-0048
#[test]
fn a_string_is_no_number() {
    for (statements, expected) in [
        ("erg n = size_of[String]();", "E1088"),
        ("erg n = align_of[String]();", "E1088"),
        ("erg x = own + seen;", "E1025"),
        ("erg x = -own;", "E1025"),
        ("erg n = own as Int;", "E1090"),
        ("erg n: Int = own;", "E1027"),
    ] {
        assert_outcome(statements, &body(statements), expected);
    }
    let same = |call: &str| {
        let verb = "verb same[T: Numeric](erg n: T) -> T { return n; }";
        outcome(&format!("{verb} verb main() {{ erg x = {call}; }}"))
    };
    assert_eq!(same("same(n: \"a\")"), "E1054");
    assert_eq!(same("same[String](n: \"a\")"), "E1054");
}
