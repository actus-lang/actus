//! The names that a type parameter may have (ADR-0068).

use actus::lexer::scan;
use actus::parser::{ParseError, ParseErrorCode, parse};

/// The types that the language declares.
const LANGUAGE_TYPES: [&str; 28] = [
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "Int",
    "Usize",
    "f32",
    "f64",
    "Bool",
    "String",
    "Void",
    "Buffer",
    "Array",
    "Map",
    "VolatileAddress",
    "VolatileWriteAddress",
    "Arena",
    "Region",
    "Boxed",
    "Option",
    "Result",
    "SerializationError",
];

fn parsed(source: &str) -> Result<(), ParseError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "{source}: {errors:?}");
    parse(tokens).map(|_| ())
}

/// A name that the signature already reads as a type of the language is no name for what the
/// caller fills in; the fault stands at the name.
/// REQ-TYPE-0066
#[test]
fn a_type_parameter_has_no_name_of_a_type_of_the_language() {
    for name in LANGUAGE_TYPES {
        let source = format!("verb f[A, {name}: Numeric](dat x: A) {{ }}");
        let error = parsed(&source).expect_err(&source);
        assert_eq!(error.code, ParseErrorCode::LanguageTypeParameter, "{source}");
        assert_eq!(&source[error.span.start..error.span.end], name, "{source}");
    }
}

/// REQ-TYPE-0066
#[test]
fn every_declaration_with_type_parameters_keeps_the_rule() {
    let declarations = [
        "verb f[NAME](dat x: NAME) -> NAME { return x; }",
        "verb f[NAME: Usize]() -> Int { return NAME as Int; }",
        "role R { verb r(abs self: Self); } struct S { n: Int, } \
         perform R for S { verb r[NAME](abs self: S) { } }",
        "unsafe extern \"C\" verb f[NAME](abs x: Region[NAME]) -> Int;",
        "struct S[NAME] { held: NAME, }",
        "struct S[NAME: Usize] { cells: Array[Int, NAME], }",
        "enum E[NAME] { Held(NAME), Empty, }",
    ];
    for declaration in declarations {
        let own = declaration.replace("NAME", "Kind");
        assert_eq!(parsed(&own), Ok(()), "{own}");
        let taken = declaration.replace("NAME", "Boxed");
        let error = parsed(&taken).expect_err(&taken);
        assert_eq!(error.code, ParseErrorCode::LanguageTypeParameter, "{taken}");
    }
}

/// A type of the standard library and a declared type of a language name are no type parameter
/// that the rule is about.
/// REQ-TYPE-0066
#[test]
fn a_name_that_the_language_does_not_declare_stays_accepted() {
    for source in [
        "verb f[BoxedError](dat x: BoxedError) { }",
        "verb f[Integer: Numeric](dat x: Integer) { }",
        "struct Usize { n: u8, }",
        "enum Int { A, B, }",
    ] {
        assert_eq!(parsed(source), Ok(()), "{source}");
    }
}
