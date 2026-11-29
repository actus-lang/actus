//! Tests of the Actus scanner: docstring citations and `#` comments.

use crate::actus_citations::scan_actus;

const PATH: &str = "library/std/tests/fixture.act";

const TEST_VERB: &str = "meta test\nmeta effect(\"filesystem\", \"blocking\")\nverb checks_it() -> Int {\n    return 0;\n}\n";

fn test_with_docstring(docstring: &str) -> String {
    format!("{docstring}\n{TEST_VERB}")
}

#[test]
fn requirement_and_bug_lines_of_a_test_are_read() {
    let text = test_with_docstring(
        "\"\"\"Checks it.\n\nrequirement: REQ-OWN-0001, REQ-CG-0002\nbug: BUG-0143\n\"\"\"",
    );
    let scan = scan_actus(PATH, &text);
    assert!(scan.violations.is_empty());
    let cited: Vec<_> = scan
        .tests
        .iter()
        .map(|test| (test.identifier.as_str(), test.name.as_str(), test.line))
        .collect();
    assert_eq!(cited, [("REQ-CG-0002", "checks_it", 8), ("REQ-OWN-0001", "checks_it", 8)]);
    assert!(scan.tests.iter().all(|test| !test.skipped));
}

#[test]
fn single_line_test_docstring_is_read() {
    let scan = scan_actus(PATH, &test_with_docstring("\"\"\"requirement: REQ-OWN-0001\"\"\""));
    assert!(scan.violations.is_empty());
    assert_eq!(scan.tests.len(), 1);
}

#[test]
fn line_of_bare_identifiers_in_a_test_docstring_is_reported_as_the_rust_form() {
    let scan =
        scan_actus(PATH, &test_with_docstring("\"\"\"Checks it.\nREQ-OWN-0001, BUG-0143\n\"\"\""));
    assert!(scan.tests.is_empty());
    assert_eq!(scan.violations.len(), 1);
    assert_eq!(scan.violations[0].line, 2);
    assert!(scan.violations[0].message.contains("Rust form"));
}

#[test]
fn identifier_in_prose_of_a_test_docstring_is_reported() {
    let scan = scan_actus(PATH, &test_with_docstring("\"\"\"Checks REQ-OWN-0001 well.\"\"\""));
    assert!(scan.tests.is_empty());
    assert!(scan.violations[0].message.contains("only on `requirement:` and `bug:` lines"));
}

#[test]
fn bug_identifier_on_a_requirement_line_is_reported() {
    let scan = scan_actus(PATH, &test_with_docstring("\"\"\"requirement: BUG-0143\"\"\""));
    assert!(scan.tests.is_empty());
    assert_eq!(scan.violations.len(), 1);
}

#[test]
fn malformed_identifier_on_a_requirement_line_is_reported() {
    let scan = scan_actus(PATH, &test_with_docstring("\"\"\"requirement: REQ-OWN-99\"\"\""));
    assert_eq!(scan.violations.len(), 1);
}

#[test]
fn docstring_of_an_ordinary_verb_cites_code() {
    let text = "\"\"\"Releases the arena (REQ-CLEAN-0001).\"\"\"\nverb release() -> Int {\n    return 0;\n}\n";
    let scan = scan_actus(PATH, text);
    assert!(scan.tests.is_empty());
    assert_eq!(scan.code.len(), 1);
    assert_eq!(scan.code[0].identifier, "REQ-CLEAN-0001");
    assert_eq!(scan.code[0].line, 1);
}

#[test]
fn file_docstring_cites_code_across_lines() {
    let scan = scan_actus(PATH, "\"\"\"\nStreams.\nSee REQ-STD-0002.\n\"\"\"\nopen io;\n");
    assert_eq!(scan.code.len(), 1);
    assert_eq!(scan.code[0].line, 3);
}

#[test]
fn requirement_line_of_a_non_test_docstring_is_a_code_citation() {
    let scan = scan_actus(
        PATH,
        "\"\"\"Does it.\nrequirement: REQ-OWN-0001\n\"\"\"\nverb does() -> Int {\n    return 0;\n}\n",
    );
    assert!(scan.tests.is_empty());
    assert_eq!(scan.code.len(), 1);
}

#[test]
fn hash_comment_with_an_identifier_is_reported() {
    let scan = scan_actus(PATH, "# REQ-OWN-0001 is checked here\nverb v() -> Int { return 0; }\n");
    assert_eq!(scan.violations.len(), 1);
    assert_eq!(scan.violations[0].line, 1);
    assert!(scan.violations[0].message.contains("`#` comment"));
}

#[test]
fn trailing_hash_comment_with_an_identifier_is_reported() {
    let scan = scan_actus(PATH, "verb v() -> Int { return 0; } # REQ-OWN-0001\n");
    assert_eq!(scan.violations.len(), 1);
}

#[test]
fn hash_inside_a_string_literal_is_not_a_comment() {
    let text = "verb v() -> Int { erg s = \"a \\\" # REQ-OWN-0001\"; return 0; }\n";
    let scan = scan_actus(PATH, text);
    assert!(scan.violations.is_empty());
}

#[test]
fn hash_comment_without_an_identifier_is_fine() {
    let scan = scan_actus(PATH, "# a note\nverb v() -> Int { return 0; }\n");
    assert!(scan.violations.is_empty());
}

#[test]
fn test_without_a_docstring_cites_nothing() {
    let scan = scan_actus(PATH, TEST_VERB);
    assert!(scan.tests.is_empty());
    assert!(scan.violations.is_empty());
}

#[test]
fn blank_line_and_comment_between_docstring_and_meta_test_keep_the_test() {
    let text = "\"\"\"requirement: REQ-OWN-0001\"\"\"\n\n# a note\nmeta test\nverb checks_it() -> Int { return 0; }\n";
    let scan = scan_actus(PATH, text);
    assert!(scan.violations.is_empty());
    assert_eq!(scan.tests.len(), 1);
}

#[test]
fn repeated_identifier_in_an_actus_test_counts_once() {
    let scan = scan_actus(
        PATH,
        &test_with_docstring("\"\"\"requirement: REQ-OWN-0001, REQ-OWN-0001\"\"\""),
    );
    assert_eq!(scan.tests.len(), 1);
}
