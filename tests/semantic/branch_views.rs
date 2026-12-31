//! An `if` or `case` value whose branches yield a view is a view itself (ADR-0146 [B7]): its
//! origins are the origins of every branch that yields a view, it is rejected in every owner
//! position like a single view, and an `abs` binding of it freezes every one of those origins
//! until the binding ends. A value with one branch that is a view and another that is a fresh
//! owner may still refer to the buffer, so it is a view as well (bug #201).

use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Owned { erg b: Buffer, } struct Held { abs b: Buffer, } \
verb sub(abs input: Buffer) -> abs Buffer { return input; } ";

const FIRST: &str = "raw_slice(buffer: abs buffer, start: 0, length: 1)";
const SECOND: &str = "raw_slice(buffer: abs other, start: 0, length: 1)";

/// A program whose `main` owns `buffer` and `other`, has a `flag`, and runs `body`, where
/// `FIRST` and `SECOND` stand for views of `buffer` and of `other`.
fn in_main(body: &str) -> String {
    let body = body.replace("FIRST", FIRST).replace("SECOND", SECOND);
    format!(
        "{PRELUDE}verb main() {{ erg buffer = Buffer[4]; erg other = Buffer[4]; \
         erg flag = true; {body} }}"
    )
}

fn assert_each(cases: &[(&str, &str)]) {
    for (body, expected) in cases {
        assert_outcome(body, &in_main(body), expected);
    }
}

/// REQ-VIEW-0094, BUG-0201
#[test]
fn an_erg_binding_of_a_branch_view_is_rejected() {
    assert_each(&[
        ("erg view = if flag { FIRST } else { SECOND }; drop(view);", "E1019"),
        ("erg view = if flag { FIRST } else { Buffer[1] }; drop(view);", "E1019"),
        ("erg view = if flag { Buffer[1] } else { sub(input: abs other) }; drop(view);", "E1019"),
        (
            "abs seen = ref buffer; erg view = if flag { seen } else { Buffer[1] }; drop(view);",
            "E1019",
        ),
        ("erg view = case flag { true => FIRST, false => Buffer[1], }; drop(view);", "E1019"),
        (
            "erg view = if flag { Buffer[1] } else if flag { Buffer[2] } else { FIRST }; drop(view);",
            "E1019",
        ),
    ]);
}

/// A `String` that a verb observes stays with its owner, whichever branch names it, while a branch
/// that names an owner of the verb hands it over.
///
/// GitHub issue #295.
/// REQ-VIEW-0094
#[test]
fn a_branch_that_observes_a_string_makes_no_owner() {
    for (body, expected) in [
        ("erg x = if on { p } else { q }; drop(x);", "E1019"),
        ("erg x = if on { \"a\" } else { q }; drop(x);", "E1019"),
        ("erg x = if on { ref p } else { ref q }; drop(x);", "E1019"),
        ("erg x = case on { true => ref n.name, _ => \"a\", }; drop(x);", "E1019"),
        ("erg x = Named { name: if on { p } else { \"a\" }, }; drop(x);", "E1019"),
        ("return if on { p } else { \"a\" };", "E1018"),
        ("return case on { true => p, _ => q, };", "E1018"),
        ("abs x: String = ref if on { p } else { \"a\" }; println(string: abs x);", "accepted"),
        ("println(string: if on { p } else { \"a\" });", "accepted"),
        ("erg k = \"k\"; erg x = if on { k } else { \"a\" }; return x;", "accepted"),
    ] {
        let source = format!(
            "struct Named {{ erg name: String, }} verb f(abs p: String, abs q: String, \
             abs n: Named, erg on: Bool) -> String {{ {body} return \"end\"; }} verb main() {{ }}"
        );
        assert_outcome(body, &source, expected);
    }
}

/// REQ-VIEW-0094, BUG-0201
#[test]
fn a_branch_view_is_not_stored_as_an_owner() {
    assert_each(&[
        ("erg kept = Buffer[1]; kept = if flag { FIRST } else { Buffer[2] }; drop(kept);", "E1019"),
        ("erg held = Owned { b: if flag { FIRST } else { Buffer[2] }, }; drop(held);", "E1019"),
    ]);
}

/// REQ-VIEW-0094, BUG-0201
#[test]
fn a_branch_view_is_not_returned_as_an_owned_value() {
    for (label, declaration) in [
        (
            "raw_slice",
            "verb f(abs input: Buffer) -> Buffer { \
             return if true { raw_slice(buffer: abs input, start: 0, length: 1) } \
             else { Buffer[1] }; }",
        ),
        (
            "abs result",
            "verb f(abs input: Buffer) -> Buffer { \
             return if true { Buffer[1] } else { sub(input: abs input) }; }",
        ),
    ] {
        let source = format!("{PRELUDE}{declaration} verb main() {{ }}");
        assert_outcome(label, &source, "E1018");
    }
}

/// REQ-VIEW-0094, REQ-VIEW-0069, BUG-0201, BUG-0207
#[test]
fn an_abs_binding_of_a_branch_view_freezes_every_origin() {
    assert_each(&[
        (
            "abs view = ref if flag { FIRST } else { SECOND }; drop(buffer); println(int: view[0]);",
            "E1009",
        ),
        (
            "abs view = ref if flag { FIRST } else { SECOND }; drop(other); println(int: view[0]);",
            "E1009",
        ),
        (
            "erg fresh = Buffer[1]; abs view = ref if flag { FIRST } else { sub(input: abs fresh) }; \
             drop(buffer); println(int: view[0]);",
            "E1009",
        ),
        (
            "abs view = ref case flag { true => FIRST, false => SECOND, }; \
             drop(other); println(int: view[0]);",
            "E1009",
        ),
        (
            "abs view = ref if flag { sub(input: abs buffer) } else { SECOND }; \
             append(handle: ins buffer, byte: 1); println(int: view[0]);",
            "E1016",
        ),
        ("erg held = Held { b: if flag { FIRST } else { SECOND }, }; drop(other);", "E1009"),
    ]);
}

/// REQ-VIEW-0094, REQ-VIEW-0071, BUG-0207
#[test]
fn the_origins_of_a_branch_view_thaw_when_its_binding_ends() {
    assert_each(&[
        (
            "{ abs view = ref if flag { FIRST } else { SECOND }; println(int: view[0]); } \
             drop(buffer); drop(other);",
            "accepted",
        ),
        (
            "{ erg fresh = Buffer[1]; \
             abs view = ref if flag { FIRST } else { sub(input: abs fresh) }; \
             println(int: view[0]); } append(handle: ins buffer, byte: 1);",
            "accepted",
        ),
    ]);
}

/// REQ-VIEW-0094
#[test]
fn a_branch_value_without_a_view_is_unchanged() {
    assert_each(&[
        ("erg view = if flag { Buffer[1] } else { Buffer[2] }; drop(view);", "accepted"),
        (
            "erg count = 3; erg value = if flag { count } else { 1 }; println(int: value);",
            "accepted",
        ),
    ]);
    let scalar = format!(
        "{PRELUDE}verb pick(abs count: Int, abs flag: Bool) -> Int {{ \
         erg value = if flag {{ count }} else {{ 1 }}; return value; }} verb main() {{ }}"
    );
    assert_outcome("abs scalar", &scalar, "accepted");
}

/// The diagnostic that analysing `source` reports: its code, the byte offset it points at and
/// its message.
fn rejection(source: &str) -> (String, usize, String) {
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = actus::parser::parse(tokens).expect("the program should parse");
    let error = actus::semantic::analyze(&program).expect_err("the program should be rejected");
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    (diagnostic.code().to_owned(), error.span.start, diagnostic.message().to_owned())
}

/// An `abs` binding of an `if` or `case` whose branches mix a fresh owner and a view would hold
/// an owner on one path and none on the other, so the release at its scope end would depend on
/// the path taken. It is rejected with `E1061` at the `if` or `case`, and the message says what
/// each path leaves and how to write the difference.
///
/// REQ-VIEW-0094, REQ-CLEAN-0082, REQ-CLEAN-0024, BUG-0207
#[test]
fn an_abs_binding_of_a_fresh_owner_on_one_branch_and_a_view_on_another_is_rejected() {
    let cases = [
        ("abs view = ref if flag { FIRST } else { Buffer[1] };", "if flag"),
        ("abs view = ref if flag { sub(input: abs buffer) } else { Buffer[1] };", "if flag"),
        ("abs seen = ref buffer; abs view = ref if flag { seen } else { Buffer[1] };", "if flag"),
        ("abs view = ref if flag { Buffer[1] } else if flag { Buffer[2] } else { SECOND };", "if"),
        ("abs view = ref case flag { true => Buffer[5], false => FIRST, };", "case flag"),
        ("abs view = ref (if flag { ref buffer } else { Buffer[1] });", "if flag"),
    ];
    for (body, construct) in cases {
        let source = in_main(&format!("{body} println(int: view[0]);"));
        let (code, start, message) = rejection(&source);
        assert_eq!(code, "E1061", "{body}: {message}");
        assert!(source[start..].starts_with(construct), "{body}: points at {}", &source[start..]);
        let keyword = construct.split(' ').next().unwrap_or(construct);
        for words in [
            format!("the branches of this `{keyword}` leave `view` in different states"),
            "a fresh value that only `view` holds".to_owned(),
            "only observes a value another owner holds".to_owned(),
            "write the difference".to_owned(),
        ] {
            assert!(message.contains(&words), "{body}: `{words}` is missing from: {message}");
        }
    }
}

/// An `abs` binding of an `if` or `case` whose branches all yield views, or all make fresh
/// owners, leaves the same state on every path and is accepted; so is the program that writes
/// the difference with two bindings.
///
/// REQ-VIEW-0094, REQ-CLEAN-0082, BUG-0207
#[test]
fn an_abs_binding_of_branches_that_agree_is_accepted() {
    assert_each(&[
        ("abs view = ref if flag { FIRST } else { SECOND }; println(int: view[0]);", "accepted"),
        (
            "abs view = ref case flag { true => Buffer[5], false => Buffer[1], }; \
             println(int: view[0]);",
            "accepted",
        ),
        (
            "abs view = ref if flag { Buffer[2] } else if flag { Buffer[3] } else { Buffer[1] }; \
             println(int: view[0]);",
            "accepted",
        ),
        (
            "abs fresh = ref Buffer[1]; abs view = ref if flag { FIRST } else { fresh }; \
             println(int: view[0]);",
            "accepted",
        ),
    ]);
}
