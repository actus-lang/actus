use actus::ast::{ReturnAccess, TopLevelDecl};
use actus::lexer::scan;
use actus::parser::parse;

fn parse_source(source: &str) -> actus::ast::Program {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    parse(tokens).expect("source should parse")
}

#[test]
fn parses_abs_returns_on_verbs_role_methods_and_external_verbs() {
    let program = parse_source(
        "verb view(abs source: Buffer) -> abs Slice { return source; } role Reader { verb view(abs self: Self) -> abs Slice; } unsafe extern \"C\" verb c_view(abs source: Buffer) -> abs Slice;",
    );
    let TopLevelDecl::Verb(verb) = &program.declarations[0] else { panic!("expected verb") };
    assert_eq!(verb.return_type.as_ref().unwrap().access, ReturnAccess::Abs);
    let TopLevelDecl::Role(role) = &program.declarations[1] else { panic!("expected role") };
    assert_eq!(role.methods[0].return_type.as_ref().unwrap().access, ReturnAccess::Abs);
    let TopLevelDecl::ExternalVerb(external) = &program.declarations[2] else {
        panic!("expected external verb")
    };
    assert_eq!(external.return_type.as_ref().unwrap().access, ReturnAccess::Abs);
}

#[test]
fn rejects_abs_in_non_return_type_positions() {
    let (tokens, errors) = scan("verb broken(erg input: abs Buffer) -> Int { return 0; }");
    assert!(errors.is_empty());
    assert!(parse(tokens).is_err());

    let (tokens, errors) = scan("verb broken() -> Int abs { return 0; }");
    assert!(errors.is_empty());
    assert!(parse(tokens).is_err());
}

fn parse_failure(source: &str) -> actus::parser::ParseError {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    parse(tokens).expect_err("source should not parse")
}

#[test]
fn a_verb_value_without_return_names_the_fix() {
    let error = parse_failure("verb pick(erg v: Int) -> Int { v + 1 }");
    assert!(matches!(
        error.kind,
        actus::parser::ParseErrorKind::Return(actus::parser::ReturnSyntaxFault::ValueWithoutReturn)
    ));
}

#[test]
fn a_trailing_if_without_return_names_the_fix() {
    let error = parse_failure("verb pick(erg v: Int) -> Int { if v > 10 { 3 } else { 1 } }");
    assert!(matches!(
        error.kind,
        actus::parser::ParseErrorKind::Return(actus::parser::ReturnSyntaxFault::ValueWithoutReturn)
    ));
}

#[test]
fn a_missing_semicolon_in_a_verb_without_a_value_keeps_the_old_error() {
    for source in ["verb main() { run() }", "verb main() -> Void { run() }"] {
        let error = parse_failure(source);
        assert!(
            matches!(error.kind, actus::parser::ParseErrorKind::UnexpectedToken { .. }),
            "unexpected error for `{source}`: {:?}",
            error.kind
        );
    }
}

#[test]
fn an_if_value_keeps_its_branch_values() {
    parse_source("verb pick(erg v: Int) -> Int { erg x = if v > 10 { 3 } else { 1 }; return x; }");
}

#[test]
fn a_missing_semicolon_before_a_statement_keeps_the_old_error() {
    let error = parse_failure("verb main() { erg a = 1 erg b = 2; }");
    assert!(matches!(error.kind, actus::parser::ParseErrorKind::UnexpectedToken { .. }));

    let error = parse_failure("verb main() { run() erg b = 2; }");
    assert!(matches!(error.kind, actus::parser::ParseErrorKind::UnexpectedToken { .. }));
}

/// The code and the message of the fault that the parser reports for `source`, and the text
/// that the fault points at with the offset where that text starts.
fn return_fault(source: &str) -> (String, String, String, usize) {
    let error = parse_failure(source);
    let diagnostic = actus::diagnostics::parse_diagnostic(&error);
    let place = source[error.span.start..error.span.end].to_owned();
    (diagnostic.code().to_owned(), diagnostic.message().to_owned(), place, error.span.start)
}

const RETURN_WITHOUT_VALUE: &str = "`return` without a value; write the value this verb hands to its caller, as in `return <expression>;`";

const RETURN_WITHOUT_RESULT: &str = "this verb hands nothing to its caller, so it has no `return`; it ends at the end of its body: remove the `return` and choose what runs with `if` and `else`";

/// Asserts that `source` is `E1028` at its first `return;`, with the message that names the fix.
fn assert_return_without_value(source: &str) {
    let (code, message, place, start) = return_fault(source);
    assert_eq!((code.as_str(), message.as_str()), ("E1028", RETURN_WITHOUT_VALUE), "{source}");
    assert_eq!(place, "return;", "{source}");
    assert_eq!(Some(start), source.find("return;"), "{source}");
}

/// Asserts that `source` is `E1172` at the keyword of its first `return`, with the message
/// that names the fix.
fn assert_return_without_result(source: &str) {
    let (code, message, place, start) = return_fault(source);
    assert_eq!((code.as_str(), message.as_str()), ("E1172", RETURN_WITHOUT_RESULT), "{source}");
    assert_eq!(place, "return", "{source}");
    assert_eq!(Some(start), source.find("return"), "{source}");
}

/// A result type of every family: scalars, types of the language, declared types, type
/// applications, and results that the caller only observes.
const RESULT_TYPES: [&str; 28] = [
    "Int",
    "Bool",
    "String",
    "Buffer",
    "u7",
    "u32",
    "i64",
    "i128",
    "Usize",
    "f32",
    "f64",
    "Array[Int, 4]",
    "Array[Pair, 2]",
    "Map",
    "Region[u8]",
    "SerializationError",
    "VolatileAddress[Registers]",
    "VolatileWriteAddress[Registers]",
    "Pair",
    "Fault",
    "Holder[Int]",
    "Boxed[Pair]",
    "Result[Int, Fault]",
    "Result[Void, Fault]",
    "Option[Int]",
    "abs Buffer",
    "abs Pair",
    "abs u32",
];

/// A `return` hands the value of the verb to its caller and names it, so one without a value
/// is rejected whatever the type of the result. Release 0.8.0 rejected it only for `Int`,
/// `Bool`, `String`, `Buffer` and `Array`; with any other result the check passed and code
/// generation failed.
///
/// BUG-0283, REQ-OWN-0108, REQ-OWN-0106
#[test]
fn a_return_without_a_value_is_e1028_whatever_the_type_of_the_result() {
    for result in RESULT_TYPES {
        assert_return_without_value(&format!("verb pick() -> {result} {{ return; }}"));
    }
}

/// The rule holds for every verb with a body (a method of a `perform`, a generic verb, a test,
/// the entry point), for a `return` at any depth of the body, for one that no path reaches,
/// and whatever type a call gives a type parameter that stands for the result. Release 0.8.0
/// accepted the programs whose `return;` no path reaches, and ran them.
///
/// BUG-0283, REQ-OWN-0108
#[test]
fn a_return_without_a_value_is_e1028_in_every_kind_of_verb_and_at_any_depth() {
    for source in [
        "role Maker { verb make(abs self: Self) -> u32; } \
         perform Maker for Pair { verb make(abs self: Pair) -> u32 { return; } }",
        "verb pick[T](dat t: T) -> T { return; }",
        "verb pick[T](dat t: T) -> Holder[T] { return; }",
        "verb pick[T]() -> T { return; } verb main() { pick[Void](); }",
        "meta test verb pick() -> u32 { return; }",
        "verb main() -> u32 { return; }",
        "verb pick(erg flag: Bool) -> u32 { if flag { return; } return 1u32; }",
        "verb pick(erg flag: Bool) -> u32 { if flag { note(); } else { return; } return 1u32; }",
        "verb pick() -> u32 { loop { return; } }",
        "verb pick() -> u32 { for erg i in 0..3 { return; } return 1u32; }",
        "verb pick() -> u32 { { { return; } } }",
        "verb pick(erg flag: Bool) -> u32 { \
         case flag { true => { return; }, false => { return 2u32; }, }; }",
        "verb pick(erg flag: Bool) -> u32 { \
         return case flag { true => { return; }, false => { return 2u32; }, }; }",
        "verb pick(erg flag: Bool) -> u32 { return if flag { return; } else { 2u32 }; }",
        "verb pick(erg flag: Bool) -> u32 { erg x = if flag { return; } else { 2u32 }; return x; }",
        "verb pick(abs r: Result[u32, Fault]) -> Result[u32, Fault] { erg x = r?; return; }",
        "verb pick() -> u32 { return 7u32; return; }",
        "verb pick() -> Pair { return Pair { left: 1, right: 2, }; return; }",
        "verb pick() -> u32 { loop { return 7u32; } return; }",
        "verb pick(erg flag: Bool) -> u32 { \
         if flag { return 1u32; } else { return 2u32; } return; }",
    ] {
        assert_return_without_value(source);
    }
}

/// What follows `return` in a verb that returns nothing: no value, a value of every kind, a
/// `case` or an `if` whose arms hand a value over, hand none or leave, a call of a verb that
/// returns nothing, a name that is not declared, and text that is not an expression.
const RETURN_FORMS: [&str; 23] = [
    "return;",
    "return 3;",
    "return (3);",
    "return true;",
    "return 7u32;",
    "return \"text\";",
    "return Buffer[4];",
    "return Pair { left: 1, right: 2, };",
    "return Result[Int, Fault].Ok(1);",
    "return count + 1;",
    "return pair.left;",
    "return held;",
    "return note();",
    "return missing;",
    "return case flag { true => 1, false => 2, };",
    "return if flag { 1 } else { 2 };",
    "return case flag { true => { return; }, false => { return; }, };",
    "return case flag { true => { note(); }, false => { note(); }, };",
    "return case flag { true => { }, false => { note(); }, };",
    "return case flag { true => { note(); }, _ => { erg x: Int = 1; }, };",
    "return if flag { return; } else { return; };",
    "return if flag { } else { };",
    "return (1;",
];

/// A verb that returns nothing hands nothing to its caller, so it has no `return`: every form
/// is the same fault at the keyword, in a verb that declares no result and in one that
/// declares `Void`, in every kind of verb, at any depth, and whether or not a path reaches it.
/// What follows the keyword is not read, so no other fault is reported first. Release 0.8.0
/// accepted these programs in a verb that declares no result: `verb main() { return 3; }`
/// ended the process with 3, and a returned `case` whose arms hand nothing over passed the
/// check and stopped the program when an arm ended.
///
/// BUG-0284, BUG-0286, REQ-OWN-0107
#[test]
fn every_return_in_a_verb_that_returns_nothing_is_e1172() {
    let verbs = [
        "verb pick(erg flag: Bool, erg count: Int, erg pair: Pair, dat held: Buffer){R} { {F} }",
        "verb pick[T](abs t: T, erg flag: Bool){R} { {F} }",
        "meta test verb pick(){R} { {F} }",
        "verb main(){R} { {F} }",
        "role Maker { verb make(abs self: Self){R}; } \
         perform Maker for Pair { verb make(abs self: Pair){R} { {F} } }",
        "verb pick(erg flag: Bool){R} { { { {F} } } }",
        "verb pick(erg flag: Bool){R} { if flag { {F} } note(); }",
        "verb pick(erg flag: Bool){R} { if flag { note(); } else { {F} } }",
        "verb pick(erg flag: Bool){R} { loop { {F} } }",
        "verb pick(erg flag: Bool){R} { for erg i in 0..3 { if flag { {F} } } }",
        "verb pick(erg flag: Bool){R} { case flag { true => { {F} }, false => { }, }; }",
        "verb pick(erg flag: Bool){R} { erg x = if flag { {F} } else { 2 }; }",
        "verb pick(erg flag: Bool){R} { note(); {F} note(); }",
    ];
    for verb in verbs {
        for result in ["", " -> Void"] {
            for form in RETURN_FORMS {
                let source = verb.replace("{R}", result).replace("{F}", form);
                assert_return_without_result(&source);
            }
        }
    }
}

/// In a verb that returns a value a `return` names its value, and the statement holds it: the
/// syntax tree has no `return` without one.
///
/// REQ-OWN-0108
#[test]
fn a_return_statement_holds_the_value_that_it_names() {
    let program = parse_source(
        "verb pick(erg flag: Bool) -> Int { if flag { return 1; } return case flag { true => 2, false => 3, }; }",
    );
    let TopLevelDecl::Verb(verb) = &program.declarations[0] else { panic!("expected verb") };
    let actus::ast::Stmt::If { then_branch, .. } = &verb.body.statements[0] else {
        panic!("expected a statement `if`")
    };
    let actus::ast::Stmt::Return { value: first, .. } = &then_branch.statements[0] else {
        panic!("expected a `return`")
    };
    assert!(matches!(first, actus::ast::Expr::Integer { value, .. } if value == "1"));
    let actus::ast::Stmt::Return { value: second, .. } = &verb.body.statements[1] else {
        panic!("expected a `return`")
    };
    assert!(matches!(second, actus::ast::Expr::Case { .. }));
}
