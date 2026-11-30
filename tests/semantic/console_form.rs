//! The console API of four names (ADR-0084, bug #155): `println` and `eprintln` end the line,
//! and `E1154` moves a program from the forms that step B changes or removes.

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{
    ConsoleFormRewrite, SemanticError, SemanticErrorKind, SemanticModel, analyze,
};

fn analyze_source(source: &str) -> Result<SemanticModel, SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse"))
}

fn code_of(source: &str) -> String {
    let error = analyze_source(source).expect_err("the program must be rejected");
    actus::diagnostics::semantic_diagnostic(&error).code().to_owned()
}

/// The rewrite that the `E1154` of the program carries, with the text its error spans.
fn rewrite_of(source: &str) -> (ConsoleFormRewrite, String) {
    let error = analyze_source(source).expect_err("the program must be rejected");
    let spanned = source[error.span.start..error.span.end].to_owned();
    match error.kind {
        SemanticErrorKind::ConsoleFormChanged { rewrite, .. } => (rewrite, spanned),
        other => panic!("expected E1154, found {other:?}"),
    }
}

const LABELLED: [(&str, &str); 5] = [
    ("string", "\"text\""),
    ("int", "42"),
    ("byte", "7u8"),
    ("bool", "true"),
    ("format", "\"n={}\", int: 1"),
];

/// REQ-STD-0001
#[test]
fn println_accepts_the_six_labels() {
    let source = "verb main() { erg bytes = Buffer[1]; erg text: String = \"t\"; println(string: \"text\"); println(string: abs text); println(int: 42); println(byte: 7u8); println(bool: true); println(buffer: abs bytes); println(format: \"n={}\", int: 1); println(format: \"f={}\", bool: false); }";
    analyze_source(source).expect("every label of println is accepted");
}

/// REQ-STD-0002
#[test]
fn eprintln_accepts_the_six_labels() {
    let source = "verb main() { erg bytes = Buffer[1]; erg text: String = \"t\"; eprintln(string: \"text\"); eprintln(string: abs text); eprintln(int: 42); eprintln(byte: 7u8); eprintln(bool: true); eprintln(buffer: abs bytes); eprintln(format: \"n={}\", int: 1); eprintln(format: \"f={}\", bool: false); }";
    analyze_source(source).expect("every label of eprintln is accepted");
}

/// REQ-STD-0003
#[test]
fn println_and_eprintln_have_no_value() {
    for verb in ["println", "eprintln"] {
        let source = format!("verb main() {{ erg shown = {verb}(string: \"x\"); }}");
        assert_eq!(code_of(&source), "E1141", "{verb}");
    }
}

/// REQ-STD-0003
#[test]
fn println_as_an_argument_has_no_value() {
    let source = "verb take(erg v: Int) { } verb main() { take(v: println(int: 1)); }";
    assert_eq!(code_of(source), "E1141");
}

/// REQ-STD-0004
#[test]
fn println_checks_the_label_against_the_type_like_print() {
    for verb in ["print", "println", "eprint", "eprintln"] {
        let source = format!("verb main() {{ {verb}(int: \"text\"); }}");
        let error = analyze_source(&source).expect_err("the label must match the type");
        assert!(
            matches!(
                &error.kind,
                SemanticErrorKind::InvalidIntrinsicArgument { parameter, .. } if parameter == "int"
            ),
            "{verb}: {error:?}"
        );
    }
}

/// REQ-STD-0004
#[test]
fn println_rejects_an_integer_wider_than_64_bits_like_print() {
    for verb in ["print", "println", "eprint", "eprintln"] {
        let source = format!("verb main() {{ erg a: u128 = 5u128; {verb}(int: a); }}");
        assert_eq!(code_of(&source), "E1139", "{verb}");
    }
}

/// REQ-STD-0004
#[test]
fn println_rejects_an_unknown_label() {
    for verb in ["print", "println", "eprint", "eprintln"] {
        let source = format!("verb main() {{ {verb}(text: \"x\"); }}");
        assert_eq!(code_of(&source), "E1012", "{verb}");
    }
}

/// REQ-STD-0004
#[test]
fn a_verb_that_names_every_label_of_println_receives_the_call() {
    let source = "verb println(abs string: String) -> Int { return 1; } verb main() -> Int { erg text: String = \"t\"; return println(string: abs text); }";
    analyze_source(source).expect("a verb in scope that names the label receives the call");
}

/// REQ-STD-0005
#[test]
fn print_with_a_label_that_ends_the_line_is_e1154() {
    for (label, value) in LABELLED {
        let source = format!("verb main() {{ print({label}: {value}); }}");
        assert_eq!(code_of(&source), "E1154", "print({label}:)");
    }
}

/// REQ-STD-0005
#[test]
fn eprint_with_a_label_that_ends_the_line_is_e1154() {
    for (label, value) in LABELLED {
        let source = format!("verb main() {{ eprint({label}: {value}); }}");
        assert_eq!(code_of(&source), "E1154", "eprint({label}:)");
    }
}

/// REQ-STD-0005
#[test]
fn the_rewrite_of_print_is_println_and_is_safe() {
    let (rewrite, spanned) = rewrite_of("verb main() { print(string: \"a\"); }");
    assert_eq!(
        rewrite,
        ConsoleFormRewrite { callee: "println", label: None, safe: true },
        "{rewrite:?}"
    );
    assert_eq!(spanned, "print(string: \"a\")");
}

/// REQ-STD-0005
#[test]
fn the_rewrite_of_eprint_is_eprintln_and_is_safe() {
    let (rewrite, spanned) = rewrite_of("verb main() { eprint(format: \"{}\", int: 3); }");
    assert_eq!(rewrite, ConsoleFormRewrite { callee: "eprintln", label: None, safe: true });
    assert_eq!(spanned, "eprint(format: \"{}\", int: 3)");
}

/// REQ-STD-0005
#[test]
fn the_message_of_e1154_names_the_form_to_write() {
    let error = analyze_source("verb main() { print(int: 1); }").expect_err("E1154");
    let message = actus::diagnostics::semantic_diagnostic(&error).message().to_owned();
    assert!(message.contains("write `println(...)`"), "{message}");
}

/// REQ-STD-0005
#[test]
fn a_type_error_of_print_is_reported_before_e1154() {
    assert_eq!(code_of("verb main() { print(int: \"text\"); }"), "E1021");
}

/// REQ-STD-0005
#[test]
fn a_verb_that_names_every_label_of_print_is_not_reported() {
    let source = "verb print(abs string: String) -> Int { return 1; } verb main() -> Int { erg text: String = \"t\"; return print(string: abs text); }";
    analyze_source(source).expect("a call that goes to a verb is not the intrinsic");
}

/// REQ-STD-0008
#[test]
fn print_and_eprint_of_a_buffer_are_not_reported() {
    let source = "verb main() { erg bytes = Buffer[1]; print(buffer: abs bytes); eprint(buffer: abs bytes); }";
    analyze_source(source).expect("the buffer label does not change in step B");
}

/// REQ-STD-0009
#[test]
fn println_of_a_byte_takes_a_u8_value_like_print() {
    analyze_source("verb main() { erg b: u8 = 200u8; println(byte: b); eprintln(byte: 0); }")
        .expect("a byte label takes a u8 value or a bare literal");
    assert_eq!(code_of("verb main() { erg n: u16 = 5u16; println(byte: n); }"), "E1021");
}
