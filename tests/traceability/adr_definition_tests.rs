//! Tests of the ADR scanner: definitions, retirements, references, code.

use crate::adr_definitions::scan_adr;

const PATH: &str = "docs/decisions/ADR-0900-fixture.md";

#[test]
fn definition_at_paragraph_start_is_read() {
    let scan = scan_adr(PATH, "# Title\n\n[REQ-OWN-0001] A rule.\n");
    assert!(scan.violations.is_empty());
    assert_eq!(scan.definitions.len(), 1);
    assert_eq!(scan.definitions[0].identifier, "REQ-OWN-0001");
    assert_eq!(scan.definitions[0].line, 3);
    assert_eq!(scan.definitions[0].retired_by, None);
}

#[test]
fn definition_directly_under_a_heading_is_read() {
    let scan = scan_adr(PATH, "## Rules\n[REQ-OWN-0001] A rule.\n");
    assert_eq!(scan.definitions.len(), 1);
}

#[test]
fn definitions_in_list_items_are_read() {
    let text = "- [REQ-OWN-0001] One.\n* [REQ-OWN-0002] Two.\n1. [REQ-OWN-0003] Three.\n   - [REQ-OWN-0004] Four.\n";
    let scan = scan_adr(PATH, text);
    assert!(scan.violations.is_empty());
    assert_eq!(scan.definitions.len(), 4);
}

#[test]
fn retirement_by_an_adr_is_read() {
    let scan = scan_adr(PATH, "[REQ-OWN-0001, retired by ADR-0140] Old rule.\n");
    assert!(scan.violations.is_empty());
    assert_eq!(scan.definitions[0].retired_by.as_deref(), Some("ADR-0140"));
}

#[test]
fn retirement_by_a_commit_is_read() {
    let scan = scan_adr(PATH, "[REQ-OWN-0001, retired by 3f2a9c1] Old rule.\n");
    assert!(scan.violations.is_empty());
    assert_eq!(scan.definitions[0].retired_by.as_deref(), Some("3f2a9c1"));
}

#[test]
fn malformed_retirement_is_reported() {
    let scan = scan_adr(PATH, "[REQ-OWN-0001, retired by nobody] Old rule.\n");
    assert!(scan.definitions.is_empty());
    assert_eq!(scan.violations.len(), 1);
    assert!(scan.violations[0].message.contains("malformed retirement"));
}

#[test]
fn bracketed_identifier_in_the_middle_of_a_line_is_reported() {
    let scan = scan_adr(PATH, "First line.\nSecond [REQ-OWN-0001] line.\n");
    assert!(scan.definitions.is_empty());
    assert_eq!(scan.violations.len(), 1);
    assert_eq!(scan.violations[0].line, 2);
    assert!(scan.violations[0].message.contains("bracketed outside"));
}

#[test]
fn definition_continuing_a_paragraph_is_reported() {
    let scan = scan_adr(PATH, "Text before.\n[REQ-OWN-0001] The rule.\n");
    assert!(scan.definitions.is_empty());
    assert_eq!(scan.violations.len(), 1);
    assert_eq!(scan.violations[0].line, 2);
    assert!(scan.violations[0].message.contains("start a paragraph"));
}

#[test]
fn definition_after_a_blank_line_or_a_heading_is_accepted() {
    let scan =
        scan_adr(PATH, "Text before.\n\n[REQ-OWN-0001] One.\n\n## Part\n[REQ-OWN-0002] Two.\n");
    assert!(scan.violations.is_empty(), "{:?}", scan.violations);
    assert_eq!(scan.definitions.len(), 2);
}

#[test]
fn definition_in_the_continuation_line_of_a_list_item_is_reported() {
    let scan = scan_adr(PATH, "- An item\n  [REQ-OWN-0001] continues.\n");
    assert!(scan.definitions.is_empty());
    assert!(scan.violations[0].message.contains("start a paragraph"));
}

#[test]
fn definition_not_followed_by_a_space_is_reported() {
    let scan = scan_adr(PATH, "[REQ-OWN-0001]A rule.\n");
    assert!(scan.definitions.is_empty());
    assert!(scan.violations[0].message.contains("followed by a space"));
}

#[test]
fn unknown_area_in_a_definition_is_reported() {
    let scan = scan_adr(PATH, "[REQ-ZZZ-0001] A rule.\n");
    assert!(scan.definitions.is_empty());
    assert!(scan.violations[0].message.contains("unknown requirement area"));
}

#[test]
fn definition_with_a_short_number_is_reported() {
    let scan = scan_adr(PATH, "[REQ-OWN-1] A rule.\n");
    assert!(scan.definitions.is_empty());
    assert!(scan.violations[0].message.contains("malformed requirement identifier"));
}

#[test]
fn fenced_code_is_ignored() {
    let scan = scan_adr(PATH, "```text\n[REQ-OWN-0001] shown\nREQ-OWN-0009 [REQ-BAD-1]\n```\n");
    assert!(scan.definitions.is_empty());
    assert!(scan.references.is_empty());
    assert!(scan.violations.is_empty());
}

#[test]
fn inline_code_is_ignored() {
    let scan =
        scan_adr(PATH, "Write `[REQ-OWN-0001]` or ``REQ-OWN-0002`` in a rule; `REQ-<AREA>` too.\n");
    assert!(scan.definitions.is_empty());
    assert!(scan.references.is_empty());
    assert!(scan.violations.is_empty());
}

#[test]
fn unbracketed_identifier_is_a_reference() {
    let scan = scan_adr(PATH, "See REQ-OWN-0001 and REQ-CG-0002.\n");
    let names: Vec<_> =
        scan.references.iter().map(|reference| reference.identifier.as_str()).collect();
    assert_eq!(names, ["REQ-OWN-0001", "REQ-CG-0002"]);
}

#[test]
fn malformed_reference_is_reported() {
    let scan = scan_adr(PATH, "See REQ-OWN-12 here.\n");
    assert!(scan.references.is_empty());
    assert_eq!(scan.violations.len(), 1);
}

#[test]
fn bug_identifier_in_an_adr_is_not_a_reference() {
    let scan = scan_adr(PATH, "Found by BUG-0143.\n");
    assert!(scan.references.is_empty());
    assert!(scan.violations.is_empty());
}

#[test]
fn rule_text_after_a_definition_may_refer_to_other_rules() {
    let scan = scan_adr(PATH, "[REQ-OWN-0002] Like REQ-OWN-0001 but local.\n");
    assert_eq!(scan.definitions.len(), 1);
    assert_eq!(scan.references.len(), 1);
}
