//! The role written at an intrinsic call (ADR-0134, REQ-OWN-0088, BUG-0265): an intrinsic is a
//! verb, and a participant offered in a role its table does not declare is rejected with
//! `E1016`, as at the call of a user verb. A scalar is a value and carries no role (ADR-0126).

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

fn analyze_source(source: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).map_err(|error| error.kind)
}

/// A `main` that owns a buffer `data`, an integer `count`, a byte `tag` and a string `text`, and
/// runs `body` before it returns.
fn main_with(body: &str) -> String {
    format!(
        "verb main() -> Int {{ erg data = Buffer[8]; erg count = 3; erg tag = 7u8; \
         erg text = \"hi\"; {body} return 0; }}"
    )
}

fn wrong_role(callee: &str, parameter: &str) -> SemanticErrorKind {
    SemanticErrorKind::InvalidArgumentRole {
        callee: callee.to_owned(),
        parameter: parameter.to_owned(),
        declared: None,
    }
}

/// BUG-0265, REQ-OWN-0088
#[test]
fn rejects_a_buffer_lent_to_buffer_length() {
    let error = analyze_source(&main_with("println(int: buffer_length(buffer: ins data));"))
        .expect_err("buffer_length only observes its buffer");
    assert_eq!(error, wrong_role("buffer_length", "buffer"));
}

/// BUG-0265, REQ-OWN-0088
#[test]
fn rejects_a_buffer_handed_over_to_buffer_length() {
    let error = analyze_source(&main_with("println(int: buffer_length(buffer: dat data));"))
        .expect_err("buffer_length does not receive its buffer");
    assert_eq!(error, wrong_role("buffer_length", "buffer"));
}

/// BUG-0265, REQ-OWN-0088
#[test]
fn rejects_an_observed_buffer_given_to_append() {
    let error = analyze_source(&main_with("append(handle: abs data, byte: 1);"))
        .expect_err("append fills the buffer it is lent");
    assert_eq!(error, wrong_role("append", "handle"));
}

/// BUG-0265, REQ-OWN-0088
#[test]
fn rejects_a_lent_value_given_to_copy() {
    let error = analyze_source(&main_with("erg twin = copy(value: ins count);"))
        .expect_err("copy only observes its value");
    assert_eq!(error, wrong_role("copy", "value"));
}

/// BUG-0265, REQ-OWN-0088
#[test]
fn rejects_a_string_handed_over_to_println() {
    let error = analyze_source(&main_with("println(string: dat text);"))
        .expect_err("println only observes the string it writes");
    assert_eq!(error, wrong_role("println", "string"));
}

/// BUG-0265, REQ-OWN-0088
#[test]
fn rejects_a_scalar_lent_to_println() {
    let error = analyze_source(&main_with("println(int: ins count);"))
        .expect_err("println does not update the binding of a scalar");
    assert_eq!(error, wrong_role("println", "int"));
}

/// BUG-0265, REQ-OWN-0088
#[test]
fn accepts_the_roles_the_intrinsic_table_declares() {
    analyze_source(&main_with(
        "append(handle: ins data, byte: 1); println(int: buffer_length(buffer: abs data)); \
         erg twin = copy(value: abs count); println(string: abs text); \
         println(buffer: abs data); println(int: twin);",
    ))
    .expect("the declared roles must be accepted");
}

/// BUG-0265, REQ-OWN-0088
#[test]
fn accepts_scalar_arguments_without_a_role() {
    analyze_source(&main_with(
        "append(handle: ins data, byte: tag); println(int: count); println(int: 5); \
         println(byte: tag); println(int: crc32(buffer: abs data, start: 0, end: tag));",
    ))
    .expect("a scalar is a value and needs no role");
}

/// BUG-0265, REQ-OWN-0088
#[test]
fn accepts_a_scalar_written_as_a_read_of_its_value() {
    analyze_source(&main_with(
        "println(int: erg count); println(int: abs count); println(int: dat count); \
         println(int: count);",
    ))
    .expect("a scalar written abs, erg or dat is a read of the value and stays usable");
}
