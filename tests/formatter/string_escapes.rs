//! The formatter writes a string literal back as it is written (ADR-0137, bug #169).

use actus::formatter::{
    format_program, format_program_with_comments, format_program_with_source, source_comments,
};
use actus::lexer::scan;
use actus::parser::parse;

/// Formats `source` the way `actus fmt` does: with the source, so spellings are known.
fn format_with_source(source: &str) -> String {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let comments = source_comments(source, &tokens);
    let program = parse(tokens).expect("source should parse");
    format_program_with_source(&program, source, &comments)
}

const SPELLED: &str =
    "verb main() {\n    println(string: \"a\\u{41}\\t\\\"q\\\" \\\\ \\u{1F600}\\n\");\n}\n";

/// REQ-LEX-0007, BUG-0169
#[test]
fn a_literal_with_escapes_is_written_back_exactly_as_written() {
    assert_eq!(format_with_source(SPELLED), SPELLED);
}

/// REQ-LEX-0007, BUG-0169
#[test]
fn a_formatted_literal_with_escapes_is_stable() {
    let once = format_with_source(SPELLED);
    assert_eq!(format_with_source(&once), once);
}

/// REQ-LEX-0007, BUG-0169
#[test]
fn escapes_after_a_string_that_the_formatter_lays_out_again_keep_their_spelling() {
    let source = "verb main() {\n    println(format: \"{}\\n\", int:    1 );\n    erg t: String = \"\\u{e9}\";\n}\n";
    let formatted = format_with_source(source);
    assert!(formatted.contains("\"{}\\n\""), "{formatted}");
    assert!(formatted.contains("\"\\u{e9}\""), "{formatted}");
}

/// REQ-LEX-0007, BUG-0169
#[test]
fn a_literal_formatted_without_its_source_gets_the_canonical_spelling() {
    let (tokens, _) = scan(SPELLED);
    let program = parse(tokens).expect("source should parse");
    let canonical =
        "verb main() {\n    println(string: \"aA\\t\\\"q\\\" \\\\ \u{1F600}\\n\");\n}\n";
    assert_eq!(format_program(&program), canonical);
    assert_eq!(format_program_with_comments(&program, &[]), canonical);
}

/// REQ-LEX-0007, BUG-0169
#[test]
fn a_meta_string_is_written_back_as_written() {
    let source = "meta must_use(\"say \\\"why\\\"\\u{21}\") verb status() -> Int { return 0; }\n";
    let formatted = format_with_source(source);
    assert_eq!(
        formatted,
        "meta must_use(\"say \\\"why\\\"\\u{21}\")\nverb status() -> Int {\n    return 0;\n}\n"
    );
    assert_eq!(format_with_source(&formatted), formatted);
}

/// REQ-LEX-0007, BUG-0169
#[test]
fn a_meta_target_string_is_written_back_as_written() {
    let source = "meta target(\"un\\u{69}x\")\nverb status() -> Int {\n    return 0;\n}\n";
    assert_eq!(format_with_source(source), source);
}

/// REQ-LEX-0007, BUG-0169
#[test]
fn a_meta_string_formatted_without_its_source_gets_the_canonical_spelling() {
    let source = "meta must_use(\"say \\\"why\\\"\\u{21}\") verb status() -> Int { return 0; }\n";
    let (tokens, _) = scan(source);
    let program = parse(tokens).expect("source should parse");
    assert!(format_program(&program).contains("meta must_use(\"say \\\"why\\\"!\")"));
}
