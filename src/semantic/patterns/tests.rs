//! Unit tests of the type that a `case` yields.

use super::arm_values::ArmValue;
use crate::ast::{DeclarationIdentity, Role, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::NodeYield;
use crate::semantic::expression_types::handed_value;

fn span() -> SourceSpan {
    SourceSpan::new(0, 0)
}

/// The type parameter `Int` of a verb `pick`: it is spelled like the `Int` of the language.
fn parameter_named_int() -> NodeYield {
    let identity = DeclarationIdentity::generic_parameter("pick", "Int");
    handed(&TypeName::resolved(identity, "Int", Vec::new(), None, span()))
}

fn language_int() -> NodeYield {
    handed(&TypeName::builtin("Int", Vec::new(), None, span()))
}

fn handed(type_name: &TypeName) -> NodeYield {
    handed_value(type_name).expect("the type names a declaration")
}

/// REQ-CG-0049, REQ-CLEAN-0048
///
/// Two types that are spelled alike stay two types: the `case` yields the type that its arm
/// gave, and not a type read back from the spelling on which the arms agree.
#[test]
fn a_case_yields_the_type_of_its_arm_with_its_identity() {
    let value = ArmValue { agreed: Some(parameter_named_int()), first: Some(language_int()) };

    let yielded = value.yielded(None, true).expect("the arms agree on a type");

    assert_eq!(yielded, parameter_named_int());
    assert_ne!(yielded, language_int());
}

/// REQ-CG-0049, REQ-CLEAN-0048
///
/// Arms that all leave agree on no type; a `case` whose value is used yields the type of what
/// the first of them is written with, and one whose value is discarded yields none.
#[test]
fn a_case_without_an_agreed_type_yields_the_first_value_only_when_it_is_used() {
    let value = || ArmValue { agreed: None, first: Some(parameter_named_int()) };

    assert_eq!(value().yielded(None, true), Some(parameter_named_int()));
    assert_eq!(value().yielded(None, false), None);
}

/// REQ-CLEAN-0048, REQ-CG-0081
///
/// Where no arm gives a type, the place that receives the value does. Where the arms agree on
/// one, the place judges it and does not change it: neither the type nor how the arm holds it.
#[test]
fn a_case_yields_the_declared_type_of_the_place_that_receives_it() {
    let declared = Some(parameter_named_int());
    let without = ArmValue { agreed: None, first: Some(language_int()) };
    assert_eq!(without.yielded(declared, false), declared);

    let observed = TypeName::builtin("Int", Vec::new(), Some(Role::Abs), span());
    let agreed = Some(handed(&observed));
    let value = ArmValue { agreed, first: agreed };
    assert_eq!(value.yielded(declared, false), agreed);
}
