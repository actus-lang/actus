//! Bug #39: a metadata error points at the `meta` line that is at fault, not
//! at the declaration that follows the `meta` lines.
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
fn a_fault_without_test_points_at_the_fault_line() {
    let message = parse_message("meta fault(\"write_failure\")\nverb main() { }\n");
    assert!(message.starts_with("error[E0016] at 1:1:"), "{message}");
}

#[test]
fn a_test_on_an_external_verb_points_at_the_test_line() {
    let message = parse_message("\nmeta test\nextern verb read() -> Int;\nverb main() { }\n");
    assert!(message.starts_with("error[E0017] at 2:1:"), "{message}");
}

#[test]
fn must_use_without_a_return_value_points_at_the_must_use_line() {
    let message = parse_message("meta test\nmeta must_use(\"x\")\nverb main() { }\n");
    assert!(message.starts_with("error[E0018] at 2:1:"), "{message}");
}

#[test]
fn a_repeated_attribute_points_at_the_repeating_line() {
    let message = parse_message("meta test\nmeta test\nverb main() { }\n");
    assert!(message.starts_with("error[E0013] at 2:1:"), "{message}");
}

#[test]
fn a_type_attribute_on_a_verb_points_at_that_attribute() {
    let message = parse_message("meta test\nmeta volatile\nverb main() { }\n");
    assert!(message.starts_with("error[E0008] at 2:1:"), "{message}");
}

#[test]
fn a_late_file_scope_attribute_points_at_the_file_scope_line() {
    let message = parse_message("verb first() { }\n\nmeta limitless(\"file\")\nverb main() { }\n");
    assert!(message.starts_with("error[E0011] at 3:1:"), "{message}");
}

#[test]
fn an_unsupported_role_attribute_points_at_its_line() {
    let message = parse_message("role Reader {\n    meta test\n    verb read() -> Int;\n}\n");
    assert!(message.starts_with("error[E0008] at 2:5:"), "{message}");
}

#[test]
fn a_test_with_a_fault_still_parses() {
    let (tokens, errors) = scan("meta test\nmeta fault(\"write_failure\")\nverb main() { }\n");
    assert!(errors.is_empty());
    assert!(parse(tokens).is_ok());
}
