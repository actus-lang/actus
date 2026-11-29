//! Tests of the seven checks of ADR-0131 section 6, one rule per test.

use crate::fixtures::{
    ACTUS_PATH, ADR_PATH, COVERING_TEST, ONE_RULE, RUST_PATH, analysis, clean_analysis,
    has_violation,
};
use crate::untested_list::UNTESTED_LIST_PATH;

const EMPTY_LIST: Option<&str> = Some("No entries.\n");

#[test]
fn clean_world_has_no_violation() {
    let result = clean_analysis();
    assert!(result.violations.is_empty(), "{:?}", result.violations);
    assert_eq!(result.requirements.len(), 1);
    assert_eq!(result.adrs_with_requirements, 1);
}

#[test]
fn adr_without_identifiers_is_counted_not_rejected() {
    let result = analysis("# Plain ADR\n\nNo rules.\n", "", "", EMPTY_LIST, "0.2.1");
    assert!(result.violations.is_empty());
    assert_eq!(result.adrs_without_requirements, [ADR_PATH]);
    assert_eq!(result.adrs_with_requirements, 0);
}

#[test]
fn check_1_malformed_definition_is_reported_with_its_line() {
    let result = analysis("# ADR\n\n[REQ-OWN-1] A rule.\n", "", "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, ADR_PATH, 3, "malformed requirement identifier"));
}

#[test]
fn check_1_unknown_area_in_a_citation_is_reported() {
    let result =
        analysis(ONE_RULE, "/// REQ-ZZZ-0001\n#[test]\nfn t() {}\n", "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, RUST_PATH, 1, "unknown requirement area"));
}

#[test]
fn check_2_duplicate_definition_is_reported_at_the_second() {
    let adr = "[REQ-OWN-0001] One.\n\n[REQ-OWN-0001] Again.\n";
    let result = analysis(adr, COVERING_TEST, "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(
        &result,
        ADR_PATH,
        3,
        "already defined at docs/decisions/ADR-0900-fixture.md:1"
    ));
}

#[test]
fn check_2_gap_in_an_area_is_reported() {
    let adr = "[REQ-OWN-0001] One.\n\n[REQ-OWN-0003] Three.\n";
    let rust = "/// REQ-OWN-0001, REQ-OWN-0003\n#[test]\nfn t() {}\n";
    let result = analysis(adr, rust, "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, ADR_PATH, 3, "`REQ-OWN-0002` is missing"));
}

#[test]
fn check_2_missing_first_number_is_reported() {
    let rust = "/// REQ-OWN-0002\n#[test]\nfn t() {}\n";
    let result = analysis("[REQ-OWN-0002] Two.\n", rust, "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, ADR_PATH, 1, "`REQ-OWN-0001` is missing"));
}

#[test]
fn check_2_numbers_in_any_order_without_a_gap_are_accepted() {
    let adr = "[REQ-OWN-0002] Two.\n\n[REQ-OWN-0001] One.\n";
    let rust = "/// REQ-OWN-0001, REQ-OWN-0002\n#[test]\nfn t() {}\n";
    let result = analysis(adr, rust, "", EMPTY_LIST, "0.2.1");
    assert!(result.violations.is_empty(), "{:?}", result.violations);
}

#[test]
fn check_3_test_citing_an_undefined_identifier_is_reported() {
    let rust = "/// REQ-OWN-0099\n#[test]\nfn t() {}\n";
    let result = analysis(ONE_RULE, &format!("{COVERING_TEST}{rust}"), "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, RUST_PATH, 6, "`REQ-OWN-0099` is cited but not defined"));
}

#[test]
fn check_3_code_citing_an_undefined_identifier_is_reported() {
    let rust = format!("{COVERING_TEST}/// Enforces REQ-CG-0001.\nfn f() {{}}\n");
    let result = analysis(ONE_RULE, &rust, "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, RUST_PATH, 4, "`REQ-CG-0001` is cited but not defined"));
}

#[test]
fn check_3_actus_docstring_citing_an_undefined_identifier_is_reported() {
    let actus = "\"\"\"Does it (REQ-STD-0001).\"\"\"\nverb does() -> Int { return 0; }\n";
    let result = analysis(ONE_RULE, COVERING_TEST, actus, EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, ACTUS_PATH, 1, "`REQ-STD-0001` is cited but not defined"));
}

#[test]
fn check_3_citing_a_retired_identifier_is_reported() {
    let adr = "[REQ-OWN-0001, retired by ADR-0140] Old.\n";
    let result = analysis(adr, COVERING_TEST, "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, RUST_PATH, 3, "`REQ-OWN-0001` is retired and may not be cited"));
}

#[test]
fn check_3_adr_referring_to_an_undefined_identifier_is_reported() {
    let adr = format!("{ONE_RULE}\nSee REQ-OWN-0042.\n");
    let result = analysis(&adr, COVERING_TEST, "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, ADR_PATH, 5, "`REQ-OWN-0042` is referred to but not defined"));
}

#[test]
fn check_3_adr_referring_to_a_defined_identifier_is_accepted() {
    let adr = format!("{ONE_RULE}\nSee REQ-OWN-0001.\n");
    let result = analysis(&adr, COVERING_TEST, "", EMPTY_LIST, "0.2.1");
    assert!(result.violations.is_empty());
}

#[test]
fn check_4_rule_without_a_test_is_reported_at_its_definition() {
    let result = analysis(ONE_RULE, "", "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, ADR_PATH, 3, "`REQ-OWN-0001` has no test that runs"));
}

#[test]
fn check_4_ignored_test_does_not_count_as_coverage() {
    let rust = "/// REQ-OWN-0001\n#[test]\n#[ignore]\nfn t() {}\n";
    let result = analysis(ONE_RULE, rust, "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, ADR_PATH, 3, "has no test that runs"));
    assert!(result.requirements["REQ-OWN-0001"].tests[0].skipped);
}

#[test]
fn check_4_actus_test_counts_as_coverage() {
    let actus = "\"\"\"Checks.\nrequirement: REQ-OWN-0001\n\"\"\"\nmeta test\nverb checks() -> Int { return 0; }\n";
    let result = analysis(ONE_RULE, "", actus, EMPTY_LIST, "0.2.1");
    assert!(result.violations.is_empty(), "{:?}", result.violations);
}

#[test]
fn check_4_retired_rule_needs_no_test() {
    let adr = "[REQ-OWN-0001, retired by 3f2a9c1] Old.\n";
    let result = analysis(adr, "", "", EMPTY_LIST, "0.2.1");
    assert!(result.violations.is_empty(), "{:?}", result.violations);
}

#[test]
fn check_4_rule_on_the_list_needs_no_test() {
    let list = Some("- REQ-OWN-0001 \u{2014} the test needs a fixture that does not exist.\n");
    let result = analysis(ONE_RULE, "", "", list, "0.2.1");
    assert!(result.violations.is_empty(), "{:?}", result.violations);
    assert!(result.requirements["REQ-OWN-0001"].untested);
}

#[test]
fn check_5_entry_without_a_reason_is_reported() {
    let result = analysis(ONE_RULE, "", "", Some("- REQ-OWN-0001 \u{2014} \n"), "0.2.1");
    assert!(has_violation(&result, UNTESTED_LIST_PATH, 1, "has no reason"));
}

#[test]
fn check_5_entry_naming_an_undefined_identifier_is_reported() {
    let list = Some("- REQ-OWN-0007 \u{2014} reason.\n");
    let result = analysis(ONE_RULE, COVERING_TEST, "", list, "0.2.1");
    assert!(has_violation(&result, UNTESTED_LIST_PATH, 1, "not defined in any ADR"));
}

#[test]
fn check_5_entry_naming_a_retired_identifier_is_reported() {
    let adr = "[REQ-OWN-0001, retired by ADR-0140] Old.\n";
    let list = Some("- REQ-OWN-0001 \u{2014} reason.\n");
    let result = analysis(adr, "", "", list, "0.2.1");
    assert!(has_violation(&result, UNTESTED_LIST_PATH, 1, "is retired"));
}

#[test]
fn check_5_entry_with_a_test_must_leave_the_list() {
    let list = Some("- REQ-OWN-0001 \u{2014} reason.\n");
    let result = analysis(ONE_RULE, COVERING_TEST, "", list, "0.2.1");
    assert!(has_violation(&result, UNTESTED_LIST_PATH, 1, "has a test and must leave the list"));
}

#[test]
fn check_5_entry_whose_only_test_is_ignored_may_stay() {
    let rust = "/// REQ-OWN-0001\n#[test]\n#[ignore]\nfn t() {}\n";
    let list = Some("- REQ-OWN-0001 \u{2014} reason.\n");
    let result = analysis(ONE_RULE, rust, "", list, "0.2.1");
    assert!(result.violations.is_empty(), "{:?}", result.violations);
}

#[test]
fn check_5_missing_list_file_is_reported() {
    let result = analysis(ONE_RULE, COVERING_TEST, "", None, "0.2.1");
    assert!(has_violation(&result, UNTESTED_LIST_PATH, 1, "is missing"));
}

#[test]
fn check_6_plain_comment_is_reported_through_the_analysis() {
    let rust = format!("{COVERING_TEST}// REQ-OWN-0001 here\n");
    let result = analysis(ONE_RULE, &rust, "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, RUST_PATH, 4, "plain `//` comment"));
}

#[test]
fn check_6_hash_comment_is_reported_through_the_analysis() {
    let result = analysis(ONE_RULE, COVERING_TEST, "# REQ-OWN-0001\n", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, ACTUS_PATH, 1, "`#` comment"));
}

#[test]
fn check_6_actus_form_in_a_rust_test_is_reported_through_the_analysis() {
    let rust = "/// requirement: REQ-OWN-0001\n#[test]\nfn t() {}\n";
    let result = analysis(ONE_RULE, rust, "", EMPTY_LIST, "0.2.1");
    assert!(has_violation(&result, RUST_PATH, 1, "Actus form"));
}

#[test]
fn check_7_entry_at_version_1_0_0_is_reported() {
    let list = Some("- REQ-OWN-0001 \u{2014} reason.\n");
    let result = analysis(ONE_RULE, "", "", list, "1.0.0");
    assert!(has_violation(&result, UNTESTED_LIST_PATH, 1, "must be empty from version 1.0.0"));
}

#[test]
fn check_7_entry_before_version_1_is_accepted() {
    let list = Some("- REQ-OWN-0001 \u{2014} reason.\n");
    let result = analysis(ONE_RULE, "", "", list, "0.9.9");
    assert!(result.violations.is_empty());
}

#[test]
fn check_7_empty_list_at_version_2_is_accepted() {
    let result = analysis(ONE_RULE, COVERING_TEST, "", EMPTY_LIST, "2.1.0");
    assert!(result.violations.is_empty());
}

#[test]
fn violations_are_sorted_by_path_and_line() {
    let rust = "/// REQ-OWN-0098\n#[test]\nfn a() {}\n/// REQ-OWN-0099\n#[test]\nfn b() {}\n";
    let result = analysis(ONE_RULE, rust, "", EMPTY_LIST, "0.2.1");
    let mut sorted = result.violations.clone();
    sorted.sort();
    assert_eq!(result.violations, sorted);
    assert!(result.violations.len() >= 3);
}
