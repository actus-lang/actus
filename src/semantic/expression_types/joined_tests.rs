//! Unit tests of what two arms of a conditional hand over together (REQ-CG-0081).

use crate::ast::{DeclarationIdentity, HeldType, Holding, TypeName};
use crate::lexer::SourceSpan;

use super::{NodeYield, agreed_yield};

const HOLDINGS: [Holding; 3] = [Holding::Owned, Holding::Observed, Holding::Lent];

fn value(ty: &TypeName, holding: Holding) -> NodeYield {
    let held = HeldType::of(ty).expect("the type names a declaration");
    NodeYield::Value(HeldType { holding, ..held })
}

fn language_int() -> TypeName {
    TypeName::builtin("Int", Vec::new(), None, SourceSpan::new(0, 0))
}

/// The type parameter `Int` of a verb `pick`: it is spelled like the `Int` of the language.
fn parameter_named_int() -> TypeName {
    let identity = DeclarationIdentity::generic_parameter("pick", "Int");
    TypeName::resolved(identity, "Int", Vec::new(), None, SourceSpan::new(0, 0))
}

/// REQ-CG-0081, REQ-CG-0049, REQ-CLEAN-0048
///
/// Two arms that hand over the same do agree, whatever it is; two types that are spelled alike
/// stay two types, and a value does not agree with an arm that hands nothing over.
#[test]
fn two_arms_agree_on_the_type_with_its_identity() {
    for holding in HOLDINGS {
        let parameter = value(&parameter_named_int(), holding);
        assert_eq!(agreed_yield(parameter, parameter), Some(parameter));
        assert_eq!(agreed_yield(parameter, value(&language_int(), holding)), None);
        assert_eq!(agreed_yield(parameter, NodeYield::Nothing), None);
    }
    assert_eq!(agreed_yield(NodeYield::Nothing, NodeYield::Nothing), Some(NodeYield::Nothing));
}

/// REQ-CG-0081, REQ-CG-0085
///
/// The conditional is owned only when both arms own what they hand over: its receiver cannot tell
/// which arm was taken. What is lent agrees with nothing but itself.
#[test]
fn a_view_in_one_arm_makes_the_conditional_a_view() {
    let held = |holding| value(&language_int(), holding);
    let [owned, observed, lent] = HOLDINGS.map(held);

    assert_eq!(agreed_yield(owned, observed), Some(observed));
    assert_eq!(agreed_yield(observed, owned), Some(observed));
    assert_eq!(agreed_yield(lent, owned), None);
    assert_eq!(agreed_yield(observed, lent), None);
}
