//! The console API of four names and `flush` (ADR-0084, bug #155): `println` and `eprintln` end
//! the line, `print` and `eprint` do not, and `E1154` moves a program from the `std::io` console
//! verbs that step B removed.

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

/// REQ-STD-0013
#[test]
fn print_and_eprint_with_every_label_are_accepted_and_not_reported() {
    let source = "verb main() { erg bytes = Buffer[1]; erg text: String = \"t\"; print(string: \"text\"); print(string: abs text); print(int: 42); print(byte: 7u8); print(bool: true); print(buffer: abs bytes); print(format: \"n={}\", int: 1); print(format: \"f={}\", bool: false); eprint(string: \"text\"); eprint(string: abs text); eprint(int: 42); eprint(byte: 7u8); eprint(bool: true); eprint(buffer: abs bytes); eprint(format: \"n={}\", int: 1); eprint(format: \"f={}\", bool: false); }";
    analyze_source(source).expect("print and eprint take every label and are not an E1154");
}

/// REQ-STD-0013
#[test]
fn a_type_error_of_print_is_reported_as_it_was() {
    assert_eq!(code_of("verb main() { print(int: \"text\"); }"), "E1021");
}

/// REQ-TYPE-0017, REQ-STD-0004
#[test]
fn a_verb_named_like_a_console_call_is_rejected_instead_of_receiving_the_call() {
    for name in ["print", "eprint", "println", "eprintln"] {
        let source = format!(
            "verb {name}(abs string: String) -> Int {{ return 1; }} verb main() -> Int {{ erg text: String = \"t\"; return {name}(string: abs text); }}"
        );
        assert_eq!(code_of(&source), "E1022", "{name}");
    }
}

/// The rewrite that `E1154` of the program carries, with the text its error spans.
fn removed_verb_rewrite(call: &str) -> (ConsoleFormRewrite, String) {
    rewrite_of(&format!(
        "import std::io;\nverb main() {{ erg text: String = \"t\"; erg bytes = Buffer[0]; {call}; }}"
    ))
}

/// REQ-STD-0011, REQ-STD-0012
#[test]
fn each_removed_console_verb_has_a_rewrite_to_its_console_call() {
    let forms = [
        ("io::print(text: abs text)", "print", Some("string")),
        ("io::println(text: abs text)", "println", Some("string")),
        ("io::print_int(value: 4)", "println", Some("int")),
        ("io::printb(text: abs bytes)", "print", Some("buffer")),
        ("io::printlnb(text: abs bytes)", "println", Some("buffer")),
        ("io::eprint(buffer: abs bytes)", "eprint", Some("buffer")),
        ("io::eprintln(buffer: abs bytes)", "eprintln", Some("buffer")),
        ("io::eprint_int(value: 4)", "eprintln", Some("int")),
        ("io::flush()", "flush", None),
    ];
    for (written, callee, label) in forms {
        let (rewrite, spanned) = removed_verb_rewrite(written);
        assert_eq!(rewrite, ConsoleFormRewrite { callee, label, safe: true }, "{written}");
        assert_eq!(spanned, written);
    }
}

/// REQ-STD-0012
#[test]
fn the_rewrite_of_a_call_whose_result_is_used_is_not_safe() {
    let source = "import std::io;\nverb main() { erg shown = io::print(text: \"t\"); }";
    let (rewrite, _) = rewrite_of(source);
    assert_eq!(rewrite, ConsoleFormRewrite { callee: "print", label: Some("string"), safe: false });
}

/// REQ-STD-0011
#[test]
fn the_message_of_e1154_names_the_call_to_write() {
    let source = "import std::io;\nverb main() { io::print_int(value: 1); }";
    let error = analyze_source(source).expect_err("E1154");
    let message = actus::diagnostics::semantic_diagnostic(&error).message().to_owned();
    assert!(message.contains("write `println(int: ...)`"), "{message}");
}

/// REQ-STD-0011
#[test]
fn a_removed_verb_is_recognized_under_an_alias_and_as_a_bare_name() {
    let aliased = "import std::io as console;\nverb main() { erg bytes = Buffer[0]; console::printlnb(text: abs bytes); }";
    assert_eq!(code_of(aliased), "E1154");
    let open = "import std::io;\nverb main() { erg text: String = \"t\"; println(abs text); }";
    assert_eq!(code_of(open), "E1154");
}

/// REQ-STD-0011
#[test]
fn a_verb_of_the_program_named_like_a_removed_verb_is_not_reported() {
    let source = "import std::io;\nverb print_int(erg value: Int) -> Int { return value; } verb main() -> Int { return print_int(value: 4); }";
    analyze_source(source).expect("a verb of the program keeps its call");
}

/// REQ-STD-0011
#[test]
fn a_call_of_an_unknown_name_without_an_io_import_is_not_an_e1154() {
    assert_eq!(code_of("verb main() { print_int(value: 4); }"), "E1069");
}

/// REQ-STD-0013
#[test]
fn the_new_forms_of_the_removed_calls_are_not_reported() {
    let source = "verb main() { erg bytes = Buffer[1]; print(buffer: abs bytes); eprint(buffer: abs bytes); eprintln(buffer: abs bytes); flush(); }";
    analyze_source(source)
        .expect("print, eprint, eprintln of a buffer and flush() are the new forms");
}

/// REQ-STD-0014
#[test]
fn flush_is_accepted_as_a_statement() {
    analyze_source("verb main() { flush(); }").expect("flush() is a console call");
}

/// REQ-STD-0014
#[test]
fn flush_has_no_value() {
    assert_eq!(code_of("verb main() { erg flushed = flush(); }"), "E1141");
}

/// REQ-STD-0014
#[test]
fn flush_takes_no_argument() {
    assert!(analyze_source("verb main() { flush(1); }").is_err());
}

/// REQ-STD-0009
#[test]
fn println_of_a_byte_takes_a_u8_value_like_print() {
    analyze_source("verb main() { erg b: u8 = 200u8; println(byte: b); eprintln(byte: 0); }")
        .expect("a byte label takes a u8 value or a bare literal");
    assert_eq!(code_of("verb main() { erg n: u16 = 5u16; println(byte: n); }"), "E1021");
}

/// REQ-STD-0016
#[test]
fn an_unlabelled_print_or_eprint_is_e1154_with_the_label_of_its_type() {
    let forms = [
        ("print(abs text)", "println", Some("string")),
        ("print(5)", "println", Some("int")),
        ("print(true)", "println", Some("bool")),
        ("print(abs bytes)", "print", Some("buffer")),
        ("eprint(abs text)", "eprintln", Some("string")),
        ("eprint(5)", "eprintln", Some("int")),
        ("eprint(abs bytes)", "eprint", Some("buffer")),
    ];
    for (written, callee, label) in forms {
        let source = format!(
            "verb main() {{ erg text: String = \"t\"; erg bytes = Buffer[0]; {written}; }}"
        );
        let (rewrite, spanned) = rewrite_of(&source);
        assert_eq!(rewrite, ConsoleFormRewrite { callee, label, safe: true }, "{written}");
        assert_eq!(spanned, written);
    }
}

/// REQ-STD-0016
#[test]
fn a_type_error_of_an_unlabelled_print_is_not_e1154() {
    assert_eq!(code_of("verb main() { erg b: u8 = 7u8; print(b); }"), "E1021");
}

/// The error of the program with the text it spans.
fn error_with_span(source: &str) -> (SemanticError, String) {
    let error = analyze_source(source).expect_err("the program must be rejected");
    let spanned = source[error.span.start..error.span.end].to_owned();
    (error, spanned)
}

/// REQ-STD-0017
#[test]
fn an_unlabelled_println_or_eprintln_is_e1021_with_the_label_of_its_type() {
    let forms = [
        ("println(abs text)", "println", Some("string")),
        ("println(5)", "println", Some("int")),
        ("println(true)", "println", Some("bool")),
        ("println(abs bytes)", "println", Some("buffer")),
        ("eprintln(abs text)", "eprintln", Some("string")),
        ("eprintln(5)", "eprintln", Some("int")),
        ("eprintln(abs bytes)", "eprintln", Some("buffer")),
    ];
    for (written, callee, label) in forms {
        let source = format!(
            "verb main() {{ erg text: String = \"t\"; erg bytes = Buffer[0]; {written}; }}"
        );
        let (error, spanned) = error_with_span(&source);
        assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1021", "{written}");
        let SemanticErrorKind::UnlabelledConsoleValue { rewrite, .. } = &error.kind else {
            panic!("{written}: {error:?}");
        };
        assert_eq!(*rewrite, ConsoleFormRewrite { callee, label, safe: true }, "{written}");
        assert_eq!(spanned, written);
    }
}

/// REQ-STD-0017
#[test]
fn the_message_of_an_unlabelled_println_names_the_labelled_form() {
    let (error, _) = error_with_span("verb main() { println(5); }");
    let message = actus::diagnostics::semantic_diagnostic(&error).message().to_owned();
    assert_eq!(message, "`println` names the kind of its value: write `println(int: x)`");
}

/// REQ-STD-0017
#[test]
fn an_unlabelled_byte_is_rejected_as_a_type_error_before_it_could_be_a_label() {
    assert_eq!(code_of("verb main() { erg b: u8 = 7u8; println(b); }"), "E1021");
    let (error, _) = error_with_span("verb main() { erg b: u8 = 7u8; eprintln(b); }");
    assert!(matches!(error.kind, SemanticErrorKind::InvalidIntrinsicArgument { .. }), "{error:?}");
}

/// REQ-STD-0017
#[test]
fn a_labelled_println_is_not_rejected() {
    analyze_source("verb main() { println(int: 5); eprintln(bool: true); }")
        .expect("the labelled form is the one form");
}
