//! Unit tests of the type that a `case` yields.

use super::arm_values::ArmValue;
use crate::ast::{DeclarationIdentity, HeldType, Role, TypeName};
use crate::lexer::SourceSpan;

fn span() -> SourceSpan {
    SourceSpan::new(0, 0)
}

/// The type parameter `Int` of a verb `pick`: it is spelled like the `Int` of the language.
fn parameter_named_int() -> TypeName {
    let identity = DeclarationIdentity::generic_parameter("pick", "Int");
    TypeName::resolved(identity, "Int", Vec::new(), None, span())
}

fn language_int() -> TypeName {
    TypeName::builtin("Int", Vec::new(), None, span())
}

/// REQ-CG-0049, REQ-CLEAN-0048
///
/// Two types that are spelled alike stay two types: the `case` yields the type that its arm
/// gave, and not a type read back from the spelling on which the arms agree.
#[test]
fn a_case_yields_the_type_of_its_arm_with_its_identity() {
    let value = ArmValue {
        name: Some("Int".to_owned()),
        agreed: Some(parameter_named_int()),
        written: Some("Int".to_owned()),
        first: Some(language_int()),
    };

    let yielded = value.yielded(None, true).expect("the arms agree on a type");

    assert_eq!(yielded, parameter_named_int());
    assert_eq!(yielded.name, language_int().name);
    assert_ne!(HeldType::of(&yielded), HeldType::of(&language_int()));
}

/// REQ-CG-0049, REQ-CLEAN-0048
///
/// Arms that write a `;` after their value agree on no type; a `case` whose value is used
/// yields the type of the first value, and one whose value is discarded yields none.
#[test]
fn a_case_without_an_agreed_type_yields_the_first_value_only_when_it_is_used() {
    let value = || ArmValue {
        name: None,
        agreed: None,
        written: Some("Int".to_owned()),
        first: Some(parameter_named_int()),
    };

    assert_eq!(value().yielded(None, true), Some(parameter_named_int()));
    assert_eq!(value().yielded(None, false), None);
}

/// REQ-CLEAN-0048
///
/// The place that receives the value declares its type: the `case` yields that type, and the
/// role of a view is the one of the place, not a part of the type.
#[test]
fn a_case_yields_the_declared_type_of_the_place_that_receives_it() {
    let declared = TypeName { reference_role: Some(Role::Abs), ..parameter_named_int() };
    let value = ArmValue {
        name: Some("Int".to_owned()),
        agreed: Some(language_int()),
        written: Some("Int".to_owned()),
        first: Some(language_int()),
    };

    let yielded = value.yielded(Some(&declared), false);

    assert_eq!(yielded, Some(parameter_named_int()));
}
