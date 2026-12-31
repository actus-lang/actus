//! Unit tests of the one list of the builtin names (ADR-0148, step M1): what
//! a name that nothing has resolved names, and the narrower list of the types
//! that a call constructs.

use super::declared_types::CALLED_TYPE_NAMES;
use crate::ast::{
    DeclarationIdentity, DeclarationPath, TypeName, is_type_constructor_callee, names_builtin_type,
};
use crate::lexer::SourceSpan;

fn at(start: usize) -> SourceSpan {
    SourceSpan::new(start, start + 1)
}

fn unresolved(name: &str, arguments: Vec<TypeName>) -> TypeName {
    TypeName::unresolved(name, arguments, None, at(4))
}

fn builtin_identity(name: &str) -> DeclarationIdentity {
    DeclarationIdentity::Builtin { name: name.to_owned() }
}

/// REQ-CG-0049
#[test]
fn an_unresolved_name_of_the_one_list_is_the_builtin_type_of_that_name() {
    let names = [
        "Int",
        "u7",
        "f64",
        "Void",
        "Buffer",
        "Map",
        "Option",
        "Result",
        "Arena",
        "Region",
        "Boxed",
        "Box",
        "SerializationError",
        "VolatileAddress",
        "VolatileWriteAddress",
    ];
    for name in names {
        let element = unresolved("Page", Vec::new());
        let named = unresolved(name, vec![element]).or_builtin_by_name();

        assert_eq!(named.resolved_identity(), Some(&builtin_identity(name)), "{name}");
        assert_eq!((named.name.as_str(), named.span), (name, at(4)), "{name}");
        assert!(named.arguments[0].resolved.is_none(), "{name}: a part is left as it is");
    }
}

/// REQ-CG-0049
#[test]
fn an_unresolved_name_outside_the_one_list_stays_without_an_identity() {
    for name in ["Page", "T", "Char", "Option[Int]", "option"] {
        assert!(unresolved(name, Vec::new()).or_builtin_by_name().resolved.is_none(), "{name}");
    }
}

/// REQ-CG-0049
#[test]
fn a_type_of_the_program_with_a_name_of_the_language_keeps_its_identity() {
    for name in ["Region", "Option", "Result", "Map", "Buffer", "String"] {
        let own = DeclarationIdentity::Declaration(DeclarationPath::decoded("app", "store", name));
        let declared = TypeName::resolved(own.clone(), name, Vec::new(), None, at(9));

        assert_eq!(declared.or_builtin_by_name().resolved_identity(), Some(&own), "{name}");
    }
}

/// REQ-CG-0049
#[test]
fn every_type_that_a_call_constructs_is_a_name_of_the_one_list() {
    for name in CALLED_TYPE_NAMES {
        assert!(names_builtin_type(name), "{name}");
        assert!(is_type_constructor_callee(&format!("{name}[Int]")), "{name}");
        assert!(!is_type_constructor_callee(name), "{name} without type arguments");
    }
    for callee in ["Page[Int]", "Region[u8]", "Boxed[Int]", "identity[Int]", "[Int]"] {
        assert!(!is_type_constructor_callee(callee), "{callee}");
    }
}

/// REQ-CG-0049
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "REQ-CG-0049 does not hold: a builtin type is made of `Page`")]
fn a_builtin_type_is_never_made_of_a_name_that_the_language_does_not_declare() {
    let _ = TypeName::builtin("Page", Vec::new(), None, at(0));
}

/// REQ-CG-0049
///
/// The `Buffer` that a program declares, or a type parameter of that name, is not the one of the
/// language.
#[test]
fn a_buffer_is_known_by_what_its_name_names() {
    let own = DeclarationPath::decoded("app", "store", "Buffer");
    let named = |identity| TypeName::resolved(identity, "Buffer", Vec::new(), None, at(0));

    assert!(TypeName::builtin("Buffer", Vec::new(), None, at(0)).is_buffer());
    assert!(TypeName::unresolved("Buffer", Vec::new(), None, at(0)).is_buffer());
    assert!(!named(DeclarationIdentity::Declaration(own)).is_buffer());
    assert!(!named(DeclarationIdentity::generic_parameter("pick", "Buffer")).is_buffer());
    assert!(!TypeName::builtin("Region", Vec::new(), None, at(0)).is_buffer());
}
