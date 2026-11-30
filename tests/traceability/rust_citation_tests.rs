//! Tests of the Rust scanner: test citations, code citations, rejections.

use crate::rust_citations::scan_rust;

const PATH: &str = "tests/fixture.rs";

#[test]
fn citation_line_above_a_test_is_read() {
    let scan = scan_rust(PATH, "/// REQ-OWN-0001, REQ-CG-0002\n#[test]\nfn rejects_it() {}\n");
    assert!(scan.violations.is_empty());
    let cited: Vec<_> = scan
        .tests
        .iter()
        .map(|test| (test.identifier.as_str(), test.name.as_str(), test.line))
        .collect();
    assert_eq!(cited, [("REQ-CG-0002", "rejects_it", 3), ("REQ-OWN-0001", "rejects_it", 3)]);
    assert!(scan.tests.iter().all(|test| !test.skipped));
}

#[test]
fn bug_identifier_in_a_citation_line_is_validated_and_dropped() {
    let scan = scan_rust(PATH, "/// REQ-OWN-0001, BUG-0143\n#[test]\nfn t() {}\n");
    assert!(scan.violations.is_empty());
    assert_eq!(scan.tests.len(), 1);
}

#[test]
fn malformed_bug_identifier_is_reported() {
    let scan = scan_rust(PATH, "/// BUG-143\n#[test]\nfn t() {}\n");
    assert_eq!(scan.violations.len(), 1);
    assert!(scan.violations[0].message.contains("malformed bug identifier"));
}

#[test]
fn ignored_test_is_marked_skipped() {
    let scan = scan_rust(PATH, "/// REQ-OWN-0001\n#[test]\n#[ignore = \"slow\"]\nfn t() {}\n");
    assert_eq!(scan.tests.len(), 1);
    assert!(scan.tests[0].skipped);
}

#[test]
fn bare_ignore_attribute_marks_a_test_skipped() {
    let scan = scan_rust(PATH, "/// REQ-OWN-0001\n#[ignore]\n#[test]\nfn t() {}\n");
    assert!(scan.tests[0].skipped);
}

#[test]
fn other_prose_lines_of_a_test_doc_are_allowed() {
    let scan = scan_rust(PATH, "/// Rejects a thing.\n///\n/// REQ-OWN-0001\n#[test]\nfn t() {}\n");
    assert!(scan.violations.is_empty());
    assert_eq!(scan.tests.len(), 1);
}

#[test]
fn identifier_in_prose_of_a_test_doc_is_reported() {
    let scan = scan_rust(PATH, "/// Verifies REQ-OWN-0001 well.\n#[test]\nfn t() {}\n");
    assert!(scan.tests.is_empty());
    assert_eq!(scan.violations.len(), 1);
    assert_eq!(scan.violations[0].line, 1);
    assert!(scan.violations[0].message.contains("only identifiers"));
}

#[test]
fn requirement_line_in_a_rust_test_is_reported_as_the_other_language() {
    let scan = scan_rust(PATH, "/// requirement: REQ-OWN-0001\n#[test]\nfn t() {}\n");
    assert!(scan.tests.is_empty());
    assert!(scan.violations[0].message.contains("Actus form"));
}

#[test]
fn doc_block_of_a_plain_function_is_a_code_citation() {
    let scan = scan_rust(PATH, "/// REQ-OWN-0001: rejects it.\npub(crate) fn check() {}\n");
    assert!(scan.tests.is_empty());
    assert_eq!(scan.code.len(), 1);
    assert_eq!(scan.code[0].line, 1);
}

#[test]
fn module_doc_is_a_code_citation() {
    let scan = scan_rust("src/a.rs", "//! Enforces REQ-OWN-0001.\n\nfn f() {}\n");
    assert_eq!(scan.code.len(), 1);
    assert_eq!(scan.code[0].identifier, "REQ-OWN-0001");
}

#[test]
fn doc_of_a_type_is_a_code_citation_even_with_a_test_like_line() {
    let scan = scan_rust(PATH, "/// REQ-OWN-0001\n#[derive(Debug)]\nstruct Holder;\n");
    assert!(scan.tests.is_empty());
    assert_eq!(scan.code.len(), 1);
}

#[test]
fn plain_comment_with_an_identifier_is_reported() {
    let scan = scan_rust("src/a.rs", "fn f() {}\n// REQ-OWN-0001 is enforced here\n");
    assert_eq!(scan.violations.len(), 1);
    assert_eq!(scan.violations[0].line, 2);
    assert!(scan.violations[0].message.contains("plain `//` comment"));
    assert!(scan.code.is_empty());
}

#[test]
fn string_literals_and_block_comments_are_not_read() {
    let text = "fn f() {\n    let s = \"/// REQ-OWN-0001\";\n    let t = \"// REQ-OWN-0001\";\n}\n/*\nREQ-OWN-0001\n*/\n";
    let scan = scan_rust("src/a.rs", text);
    assert!(scan.violations.is_empty());
    assert!(scan.code.is_empty());
}

#[test]
fn test_with_other_attributes_between_doc_and_function_is_a_test() {
    let scan = scan_rust(PATH, "/// REQ-OWN-0001\n#[test]\n#[cfg(unix)]\nasync fn t() {}\n");
    assert_eq!(scan.tests.len(), 1);
    assert_eq!(scan.tests[0].name, "t");
}

#[test]
fn duplicate_identifier_in_one_test_counts_once() {
    let scan = scan_rust(PATH, "/// REQ-OWN-0001, REQ-OWN-0001\n#[test]\nfn t() {}\n");
    assert_eq!(scan.tests.len(), 1);
}

#[test]
fn test_without_a_doc_block_cites_nothing() {
    let scan = scan_rust(PATH, "#[test]\nfn t() {}\n");
    assert!(scan.tests.is_empty());
    assert!(scan.violations.is_empty());
}
