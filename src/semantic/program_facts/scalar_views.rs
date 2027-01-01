//! REQ-VIEW-0016: a scalar is a value and has no view, so no value holds one.
//! A type can come to hold the view of a scalar through the type arguments
//! that a declaration hands on, and through the ones that a call gives a
//! generic verb, in any unit.

use crate::ast::{Role, TypeName};
use crate::semantic::errors::{ScalarViewTypeError, SemanticError, SemanticErrorKind};

use super::parameter_uses::ParameterUses;
use super::program::ProgramFacts;
use super::unit_facts::declaration_key;

impl ProgramFacts<'_> {
    /// Rejects, with `E1147`, a type of the program that holds a view of a scalar: where the type
    /// is declared or written, or, for one that a generic verb makes of its type parameters, at
    /// the call that gives them.
    /// REQ-VIEW-0016
    pub(super) fn reject_scalar_views(&self) -> Result<(), SemanticError> {
        let viewed = self.parameter_uses(&viewed_type);
        self.check_types(&mut |type_name, span, _| match self.scalar_view_in(type_name, &viewed) {
            Some(view) => {
                Err(SemanticError { kind: SemanticErrorKind::ScalarViewType(view), span })
            }
            None => Ok(()),
        })
    }

    /// The view of a scalar that a value of `type_name` holds.
    fn scalar_view_in(
        &self,
        type_name: &TypeName,
        viewed: &ParameterUses<'_>,
    ) -> Option<ScalarViewTypeError> {
        if type_name.reference_role == Some(Role::Abs) && is_value(type_name) {
            return Some(ScalarViewTypeError::Argument { type_name: type_name.name.clone() });
        }
        let key = declaration_key(type_name);
        let places = viewed.get(key.as_str());
        let given = type_name.arguments.iter().enumerate().find(|(place, argument)| {
            places.is_some_and(|places| places.contains(place)) && is_value(argument)
        });
        if let Some((place, argument)) = given {
            return Some(ScalarViewTypeError::Instantiation {
                declaration: type_name.name.clone(),
                parameter: self.parameter_name(type_name, place),
                type_name: argument.name.clone(),
            });
        }
        type_name.arguments.iter().find_map(|argument| self.scalar_view_in(argument, viewed))
    }
}

/// The type whose values `part` views.
fn viewed_type(part: &TypeName) -> Option<&TypeName> {
    (part.reference_role == Some(Role::Abs)).then_some(part)
}

/// Whether the type is one of the language that no participant has: a scalar, a `String`, or
/// `Void`.
/// REQ-VIEW-0016, REQ-VIEW-0128
fn is_value(type_name: &TypeName) -> bool {
    type_name.names_value() || type_name.holds_nothing()
}
