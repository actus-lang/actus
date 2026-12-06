//! Unit tests of the symbol bindings of the backends.

use super::BackendSymbolBindings;

#[test]
fn keeps_same_source_name_distinct_per_namespace() {
    let bindings = BackendSymbolBindings::new([
        ("actus_mod_left".to_owned(), "read__Int".to_owned(), "left_symbol".to_owned()),
        ("actus_mod_right".to_owned(), "read__Int".to_owned(), "right_symbol".to_owned()),
    ]);

    assert_eq!(bindings.external_symbol("actus_mod_left", "read__Int"), "left_symbol");
    assert_eq!(bindings.external_symbol("actus_mod_right", "read__Int"), "right_symbol");
    assert_eq!(bindings.external_symbol("actus_root", "read__Int"), "read__Int");
}

/// REQ-CG-0016
#[test]
fn a_provider_symbol_has_no_fallback_to_another_unit() {
    let bindings = BackendSymbolBindings::new([
        ("actus_mod_left".to_owned(), "size".to_owned(), "left_size".to_owned()),
        ("actus_mod_right".to_owned(), "size".to_owned(), "right_size".to_owned()),
    ]);

    assert_eq!(bindings.provider_symbol("actus_mod_left", "size"), Some("left_size"));
    assert_eq!(bindings.provider_symbol("actus_mod_right", "size"), Some("right_size"));
    assert_eq!(bindings.provider_symbol("actus_mod_other", "size"), None);
    assert_eq!(bindings.provider_symbol("actus_mod_left", "missing"), None);

    let one_provider = BackendSymbolBindings::new([(
        "actus_mod_left".to_owned(),
        "size".to_owned(),
        "left_size".to_owned(),
    )]);
    assert_eq!(one_provider.provider_symbol("actus_mod_right", "size"), None);
}
