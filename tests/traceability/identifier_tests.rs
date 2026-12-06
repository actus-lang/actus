//! Tests of the identifier syntax: the known areas.

use crate::identifiers::{IdentifierKind, validate};

#[test]
fn package_area_is_a_known_area() {
    assert_eq!(validate("REQ-PKG-0001"), Ok(IdentifierKind::Requirement));
}

#[test]
fn unknown_area_is_still_rejected() {
    let message = validate("REQ-ZZZ-0001").unwrap_err();
    assert!(message.contains("unknown requirement area"));
}
