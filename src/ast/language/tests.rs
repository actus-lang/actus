//! Unit tests of the one list of the builtin names (ADR-0148, step M1) and of the narrower list
//! of the types that a call constructs.

use super::declared_types::CALLED_TYPE_NAMES;
use crate::ast::{TypeName, is_type_constructor_callee, names_builtin_type};
use crate::lexer::SourceSpan;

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
    let _ = TypeName::builtin("Page", Vec::new(), None, SourceSpan::new(0, 1));
}
