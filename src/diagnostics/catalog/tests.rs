use super::{catalog_entries, catalog_entry};
use crate::diagnostics::DiagnosticCode;

const MOVED_BINDING: DiagnosticCode = DiagnosticCode::USE_AFTER_MOVE;

#[test]
fn an_entry_is_found_by_its_code() {
    let code = MOVED_BINDING.as_str();
    let entry = catalog_entry(code).expect("the code has an entry");
    assert_eq!(entry.code(), code);
    assert!(entry.markdown().starts_with(&format!("# {code}: ")));
}

#[test]
fn the_title_drops_the_code_prefix() {
    let entry = catalog_entry(MOVED_BINDING.as_str()).expect("the code has an entry");
    assert_eq!(entry.title(), "use of a moved binding");
}

#[test]
fn an_unknown_code_has_no_entry() {
    assert!(catalog_entry("no-such-code").is_none());
    assert!(catalog_entry(&MOVED_BINDING.as_str().to_lowercase()).is_none());
    assert!(catalog_entry("").is_none());
}

#[test]
fn entries_are_sorted_and_start_with_their_own_heading() {
    let codes: Vec<&str> = catalog_entries().map(|entry| entry.code()).collect();
    let mut sorted = codes.clone();
    sorted.sort_unstable();
    assert_eq!(codes, sorted);
    for entry in catalog_entries() {
        let heading = format!("# {}: ", entry.code());
        assert!(entry.markdown().starts_with(&heading), "{}", entry.code());
        assert!(!entry.title().is_empty(), "{}", entry.code());
    }
}

#[test]
fn a_lookup_names_why_a_code_has_no_entry() {
    use super::{CatalogLookupError, find_catalog_entry};
    let entry = find_catalog_entry(MOVED_BINDING.as_str()).expect("the code has an entry");
    assert_eq!(entry.code(), MOVED_BINDING.as_str());
    let malformed = find_catalog_entry("e1005").expect_err("lower case is not a code");
    assert_eq!(malformed, CatalogLookupError::Malformed { code: "e1005".to_owned() });
    assert!(malformed.to_string().starts_with("`e1005` is not a diagnostic code; expected `E`"));
    let unknown = (1..=9999)
        .map(|number| format!("E{number:04}"))
        .find(|code| {
            catalog_entry(code).is_none()
                && !DiagnosticCode::RETIRED.iter().any(|retired| retired.as_str() == code)
        })
        .expect("some code has no entry");
    let missing = find_catalog_entry(&unknown).expect_err("no such code");
    assert_eq!(missing.to_string(), format!("no entry for `{unknown}`"));
    if let Some(retired) = DiagnosticCode::RETIRED.first() {
        let error = find_catalog_entry(retired.as_str()).expect_err("retired");
        assert!(error.to_string().contains("is a retired code"), "{error}");
    }
}
