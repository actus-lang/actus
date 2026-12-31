//! Bug #41: an integer literal pattern needs an integer subject that can hold it.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

fn analysis(source: &str) -> Result<(), actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).map(|_| ())
}

fn matching(prelude: &str, subject: &str, pattern: &str) -> String {
    format!(
        "{prelude}\nverb name(abs value: {subject}) -> Int {{ return case value {{ {pattern} => 1, _ => 0, }}; }}\nverb main() {{ }}"
    )
}

#[test]
fn integer_literal_is_rejected_on_non_integer_subjects() {
    let cases = [
        ("", "Bool", "1"),
        ("", "f32", "1"),
        ("", "f64", "-1"),
        ("enum Color { Red, Green, }", "Color", "1"),
        ("struct Point { x: Int, }", "Point", "1"),
    ];
    for (prelude, subject, pattern) in cases {
        let source = matching(prelude, subject, pattern);
        let error = analysis(&source).expect_err(&source);
        let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
        assert_eq!(diagnostic.code(), "E1048", "{source}");
        let span = diagnostic.span();
        assert_eq!(&source[span.start..span.end], pattern, "{source}");
    }
}

#[test]
fn integer_subjects_accept_literals_that_fit() {
    let cases = [
        ("Int", "-1"),
        ("Int", "7"),
        ("i8", "-128"),
        ("i8", "127"),
        ("u8", "255"),
        ("u7", "127"),
        ("i3", "-4"),
        ("i3", "3"),
        ("u16", "0x10"),
        ("i64", "-5"),
        ("Usize", "5"),
    ];
    for (subject, pattern) in cases {
        let source = matching("", subject, pattern);
        analysis(&source).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

#[test]
fn integer_subjects_reject_literals_that_do_not_fit() {
    for (subject, pattern) in
        [("u8", "-1"), ("i8", "128"), ("i3", "4"), ("u7", "128"), ("Usize", "-1")]
    {
        let source = matching("", subject, pattern);
        let error = analysis(&source).expect_err(&source);
        let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
        assert_eq!(diagnostic.code(), "E1048", "{source}");
    }
}

/// The parser stopped with an internal error at the suffix (#268). The suffix names the type of
/// the subject, and the literal is held to that type.
/// REQ-TYPE-0072
#[test]
fn a_literal_may_name_the_type_of_the_subject() {
    for (subject, pattern) in [
        ("i8", "-3i8"),
        ("i8", "-128i8"),
        ("i64", "-3000000000i64"),
        ("i3", "-4i3"),
        ("i8", "3i8"),
        ("u8", "255u8"),
        ("u64", "0xffu64"),
        ("u3", "7u3"),
        ("u16", "0u16"),
    ] {
        let source = matching("", subject, pattern);
        analysis(&source).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
    for (subject, pattern, found) in [
        ("i8", "-3i16", "i16"),
        ("Int", "-3i32", "i32"),
        ("Bool", "-3i8", "i8"),
        ("i8", "-129i8", "-129i8"),
        ("u8", "-3u8", "-3u8"),
        ("u8", "3i8", "i8"),
        ("Int", "3u8", "u8"),
        ("Bool", "1u8", "u8"),
        ("u8", "256u8", "256u8"),
    ] {
        let source = matching("", subject, pattern);
        let diagnostic =
            actus::diagnostics::semantic_diagnostic(&analysis(&source).expect_err(&source));
        let message = format!("pattern type mismatch: expected `{subject}`, found `{found}`");
        assert_eq!((diagnostic.code(), diagnostic.message()), ("E1048", message.as_str()));
        let span = diagnostic.span();
        assert_eq!(&source[span.start..span.end], pattern, "{source}");
    }
}

/// REQ-TYPE-0073
#[test]
fn two_patterns_of_one_value_are_one_pattern_however_they_are_written() {
    let program = |subject: &str, first: &str, second: &str| {
        format!(
            "verb name(abs value: {subject}) -> Int {{ return case value {{ {first} => 1, {second} => 2, _ => 0, }}; }}\nverb main() {{ }}"
        )
    };
    for (first, second) in [
        ("-3i8", "-3"),
        ("-3", "-3i8"),
        ("-3", "-3"),
        ("0x10", "16"),
        ("0", "-0i8"),
        ("7", "07"),
        ("3i8", "3"),
        ("0x10", "16i8"),
    ] {
        let source = program("i8", first, second);
        let diagnostic =
            actus::diagnostics::semantic_diagnostic(&analysis(&source).expect_err(&source));
        assert_eq!(diagnostic.code(), "E1047", "{source}");
        let span = diagnostic.span();
        assert_eq!(&source[span.start..span.end], second, "{source}");
    }
    for (first, second) in [("-3i8", "3i8"), ("-3", "-4"), ("-3 if value < 0", "-3i8")] {
        let source = program("i8", first, second);
        analysis(&source).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
    // A suffix of another type is reported as that.
    let source = program("i8", "-3", "-3i16");
    let diagnostic =
        actus::diagnostics::semantic_diagnostic(&analysis(&source).expect_err(&source));
    assert_eq!(diagnostic.code(), "E1048", "{source}");
}
