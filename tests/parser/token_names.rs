//! Parse errors name the offending token as the user wrote it, never by its
//! Rust enum variant.
use actus::diagnostics::render_parse_error;
use actus::lexer::scan;
use actus::parser::parse;

fn parse_message(source: &str) -> String {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let error = parse(tokens).expect_err("source must fail to parse");
    render_parse_error(source, &error)
}

#[test]
fn an_unexpected_end_of_file_is_named_in_words() {
    let message = parse_message("verb main() -> Int {\n    return 1;\n");
    assert!(message.contains("expected `}`, found end of file"), "{message}");
    assert!(!message.contains("Eof"), "{message}");
}

#[test]
fn an_unexpected_identifier_is_named_with_its_text() {
    let message =
        parse_message("verb main() -> Int {\n    erg a: Int = 1\n    i;\n    return a;\n}\n");
    assert!(message.contains("expected `;`, found identifier `i`"), "{message}");
}

#[test]
fn an_unexpected_keyword_is_named_with_its_text() {
    let message =
        parse_message("verb main() -> Int {\n    erg a: Int = 1\n    for i in 0..3 {}\n}\n");
    assert!(message.contains("expected `;`, found keyword `for`"), "{message}");
}

#[test]
fn an_unexpected_integer_literal_is_named_with_its_text() {
    let message = parse_message("verb main() -> Int {\n    erg a: Int = 1\n    10;\n}\n");
    assert!(message.contains("expected `;`, found integer literal `10`"), "{message}");
}

#[test]
fn an_unexpected_punctuation_token_is_quoted_as_written() {
    let message = parse_message("verb main() -> Int {\n    erg a: Int = 1\n    }\n");
    assert!(message.contains("expected `;`, found `}`"), "{message}");
}

#[test]
fn an_unexpected_string_literal_is_named_without_its_content() {
    let message = parse_message("verb main() -> Int {\n    erg a: Int = 1\n    \"text\";\n}\n");
    assert!(message.contains("expected `;`, found string literal"), "{message}");
}
