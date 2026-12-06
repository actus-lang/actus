//! ADR-0139 rule R6: version requirements, caret and tilde ranges, and the
//! order and matching of pre-release versions.

use actus::configuration::{Version, VersionConstraint};

fn version(text: &str) -> Version {
    Version::parse(text).unwrap_or_else(|error| panic!("`{text}` must parse: {error}"))
}

fn requirement(text: &str) -> VersionConstraint {
    VersionConstraint::parse(text).unwrap_or_else(|error| panic!("`{text}` must parse: {error}"))
}

/// Asserts which of `versions` the requirement `text` accepts.
fn assert_matches(text: &str, accepted: &[&str], rejected: &[&str]) {
    let constraint = requirement(text);
    for candidate in accepted {
        assert!(constraint.matches(&version(candidate)), "`{text}` must accept `{candidate}`");
    }
    for candidate in rejected {
        assert!(!constraint.matches(&version(candidate)), "`{text}` must reject `{candidate}`");
    }
}

fn error_of(text: &str) -> String {
    VersionConstraint::parse(text).expect_err("requirement must be rejected").to_string()
}

/// REQ-PKG-0003
#[test]
fn a_bare_version_is_a_caret_requirement() {
    assert_matches("1.2.3", &["1.2.3", "1.9.0"], &["1.2.2", "2.0.0"]);
    assert_eq!(requirement("1.2.3").to_string(), "^1.2.3");
}

/// REQ-PKG-0003
#[test]
fn exact_requirement_accepts_one_version() {
    assert_matches("=1.4.2", &["1.4.2"], &["1.4.3", "1.4.1", "1.5.0"]);
}

/// REQ-PKG-0003
#[test]
fn comparators_are_joined_by_commas() {
    assert_matches(">=1.2, <2", &["1.2.0", "1.9.9"], &["1.1.9", "2.0.0"]);
    assert_matches(">1.2.3, <=1.4.0", &["1.2.4", "1.4.0"], &["1.2.3", "1.4.1"]);
    assert_eq!(requirement(">=1.2,<2").to_string(), ">=1.2, <2");
}

/// REQ-PKG-0003
#[test]
fn single_comparators_follow_their_operator() {
    assert_matches(">=1.4.0", &["1.4.0", "3.0.0"], &["1.3.9"]);
    assert_matches(">1.4.0", &["1.4.1"], &["1.4.0"]);
    assert_matches("<1.4.0", &["1.3.9"], &["1.4.0"]);
    assert_matches("<=1.4.0", &["1.4.0"], &["1.4.1"]);
}

/// REQ-PKG-0003
#[test]
fn partial_versions_leave_out_minor_and_patch() {
    assert_matches("^1.2", &["1.2.0", "1.9.0"], &["1.1.9", "2.0.0"]);
    assert_matches("~1", &["1.0.0", "1.9.9"], &["0.9.9", "2.0.0"]);
    assert_matches(">1.2", &["1.3.0"], &["1.2.9"]);
    assert_matches("<=1.2", &["1.2.9"], &["1.3.0"]);
    assert_matches("=1.2", &["1.2.0", "1.2.7"], &["1.3.0"]);
}

/// REQ-PKG-0003
#[test]
fn build_metadata_is_rejected_with_a_clear_message() {
    let message = error_of("^1.2.3+build.5");
    assert!(message.contains("build metadata"), "{message}");
    assert!(Version::parse("1.2.3+build").unwrap_err().to_string().contains("build metadata"));
}

/// REQ-PKG-0003
#[test]
fn malformed_requirements_are_rejected() {
    for text in ["", "^", ">=", "1.2.3.4", "^1..2", ">=1.2,", "*", "1.x", "^1.2-alpha", "^a.b.c"] {
        assert!(VersionConstraint::parse(text).is_err(), "`{text}` must be rejected");
    }
    assert!(error_of("^").contains("missing version after `^`"));
}

/// REQ-PKG-0004
#[test]
fn caret_stays_below_the_next_major_version() {
    assert_matches("^1.2.3", &["1.2.3", "1.99.0"], &["1.2.2", "2.0.0"]);
}

/// REQ-PKG-0004
#[test]
fn caret_on_zero_major_stays_in_the_minor_version() {
    assert_matches("^0.3.1", &["0.3.1", "0.3.9"], &["0.3.0", "0.4.0", "1.0.0"]);
    assert_matches("^0.0", &["0.0.0", "0.0.9"], &["0.1.0"]);
    assert_matches("^0", &["0.0.0", "0.9.9"], &["1.0.0"]);
}

/// REQ-PKG-0004
#[test]
fn caret_on_zero_zero_is_an_exact_requirement() {
    assert_matches("^0.0.3", &["0.0.3"], &["0.0.2", "0.0.4", "0.1.0"]);
}

/// REQ-PKG-0004
#[test]
fn tilde_stays_in_the_minor_version() {
    assert_matches("~1.2.3", &["1.2.3", "1.2.99"], &["1.2.2", "1.3.0"]);
    assert_matches("~1.2", &["1.2.0"], &["1.3.0"]);
}

/// REQ-PKG-0005
#[test]
fn pre_release_is_lower_than_its_release() {
    assert!(version("1.2.3-alpha.1") < version("1.2.3"));
    assert!(version("1.2.2") < version("1.2.3-alpha.1"));
}

/// REQ-PKG-0005
#[test]
fn pre_releases_are_ordered_as_semantic_versioning_2_0_orders_them() {
    let ordered = [
        "1.0.0-alpha",
        "1.0.0-alpha.1",
        "1.0.0-alpha.beta",
        "1.0.0-beta",
        "1.0.0-beta.2",
        "1.0.0-beta.11",
        "1.0.0-rc.1",
        "1.0.0",
    ];
    for pair in ordered.windows(2) {
        assert!(
            version(pair[0]) < version(pair[1]),
            "`{}` must be lower than `{}`",
            pair[0],
            pair[1]
        );
    }
}

/// REQ-PKG-0005
#[test]
fn numeric_identifiers_are_compared_by_value_and_others_lexically() {
    assert!(version("1.0.0-2") < version("1.0.0-10"));
    assert!(version("1.0.0-10") < version("1.0.0-a"));
    assert!(version("1.0.0-a") < version("1.0.0-b"));
}

/// REQ-PKG-0005
#[test]
fn invalid_pre_release_parts_are_rejected() {
    for text in ["1.0.0-", "1.0.0-01", "1.0.0-a..b", "1.0.0-a_b"] {
        assert!(Version::parse(text).is_err(), "`{text}` must be rejected");
    }
    assert_eq!(version("1.0.0-rc.1").to_string(), "1.0.0-rc.1");
}

/// REQ-PKG-0005
#[test]
fn a_pre_release_matches_only_a_requirement_that_names_one_of_its_triple() {
    assert_matches("^1.2.3", &["1.2.3"], &["1.2.4-alpha.1", "1.3.0-rc.1", "2.0.0-alpha"]);
    assert_matches(
        "^1.2.3-alpha.1",
        &["1.2.3-alpha.1", "1.2.3-beta", "1.2.3", "1.5.0"],
        &["1.2.3-alpha", "1.2.4-alpha.1", "1.3.0-beta"],
    );
    assert_matches(">=1.2.3-alpha.1, <2", &["1.2.3-rc.1"], &["1.9.0-rc.1"]);
    assert_matches("=1.2.3-beta", &["1.2.3-beta"], &["1.2.3-alpha", "1.2.3"]);
}
