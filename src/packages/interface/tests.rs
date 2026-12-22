//! Unit tests of how an interface names a type that no program can write: a
//! type whose identity the compiler made.

use std::collections::BTreeMap;

use crate::ast::{DeclarationIdentity, TypeName};
use crate::lexer::SourceSpan;

use super::canonical::TypeNames;

fn made_builtin(name: &str, arguments: Vec<TypeName>) -> TypeName {
    let identity = DeclarationIdentity::Builtin { name: name.to_owned() };
    TypeName::resolved(identity, name, arguments, None, SourceSpan::new(0, 4))
}

/// A builtin identity names a declaration only for a name of the one list.
/// The interface has no canonical form for a builtin of any other name, at
/// any depth, as it has none for a name that no declaration has.
///
/// REQ-CG-0049, REQ-PKG-0048
#[test]
fn a_builtin_of_a_name_that_the_language_does_not_declare_is_not_named_by_an_interface() {
    let series = BTreeMap::new();
    let names = TypeNames { package: "app", series: &series };

    let listed = made_builtin("Option", vec![made_builtin("f64", Vec::new())]);
    assert_eq!(names.type_text(&listed), Ok("builtin::Option[builtin::f64]".to_owned()));
    for name in ["Pair", "T", "Float"] {
        let refused = Err(format!("the type `{name}` resolves to no declaration"));
        assert_eq!(names.type_text(&made_builtin(name, Vec::new())), refused, "{name}");

        let inside = made_builtin("Option", vec![made_builtin(name, Vec::new())]);
        assert_eq!(names.type_text(&inside), refused, "{name} in a slot");
    }
}
