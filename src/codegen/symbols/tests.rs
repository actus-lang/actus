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
