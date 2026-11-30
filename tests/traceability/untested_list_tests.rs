//! Tests of the list reader: entry syntax.

use crate::untested_list::scan_untested_list;

#[test]
fn well_formed_entry_is_read() {
    let (entries, violations) =
        scan_untested_list("Intro.\n\n- REQ-OWN-0001 \u{2014} no test rejects it yet.\n");
    assert!(violations.is_empty());
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].identifier, "REQ-OWN-0001");
    assert_eq!(entries[0].line, 3);
}

#[test]
fn text_that_is_not_a_list_item_is_not_an_entry() {
    let (entries, violations) = scan_untested_list("No entries.\n");
    assert!(entries.is_empty());
    assert!(violations.is_empty());
}

#[test]
fn entry_with_an_empty_reason_is_reported() {
    let (entries, violations) = scan_untested_list("- REQ-OWN-0001 \u{2014}  \n");
    assert!(entries.is_empty());
    assert!(violations[0].message.contains("no reason"));
}

#[test]
fn entry_without_a_dash_is_reported() {
    let (entries, violations) = scan_untested_list("- REQ-OWN-0001 because\n");
    assert!(entries.is_empty());
    assert_eq!(violations.len(), 1);
}

#[test]
fn entry_with_a_hyphen_instead_of_an_em_dash_is_reported() {
    let (_, violations) = scan_untested_list("- REQ-OWN-0001 - reason\n");
    assert_eq!(violations.len(), 1);
}

#[test]
fn entry_with_a_malformed_identifier_is_reported() {
    let (entries, violations) = scan_untested_list("- REQ-OWN-1 \u{2014} reason\n");
    assert!(entries.is_empty());
    assert!(violations[0].message.contains("malformed requirement identifier"));
}

#[test]
fn entry_naming_a_bug_is_reported() {
    let (_, violations) = scan_untested_list("- BUG-0143 \u{2014} reason\n");
    assert!(violations[0].message.contains("bug identifier"));
}
