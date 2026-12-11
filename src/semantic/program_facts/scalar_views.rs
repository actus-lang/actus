//! REQ-VIEW-0016: a scalar is a value and has no view, so no value holds one.
//! A type can come to hold the view of a scalar through the type arguments
//! that a declaration hands on, and through the ones that a call gives a
//! generic verb, in any unit.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{DeclarationIdentity, GenericParam, Role, TypeName, primitive_type};
use crate::semantic::errors::{ScalarViewTypeError, SemanticError, SemanticErrorKind};

use super::program::ProgramFacts;
use super::unit_facts::{Storage, TypeShape, declaration_key};

/// The type parameters, by declaration key and place in the list, whose values the type holds
/// views of.
type ViewedParameters<'a> = BTreeMap<&'a str, BTreeSet<usize>>;

impl ProgramFacts<'_> {
    /// Rejects, with `E1147`, a type of the program that holds a view of a scalar: where the type
    /// is declared or written, or, for one that a generic verb makes of its type parameters, at
    /// the call that gives them.
    /// REQ-VIEW-0016
    pub(super) fn reject_scalar_views(&self) -> Result<(), SemanticError> {
        let viewed = self.viewed_parameters();
        self.check_types(&mut |type_name, span, _| match self.scalar_view_in(type_name, &viewed) {
            Some(view) => {
                Err(SemanticError { kind: SemanticErrorKind::ScalarViewType(view), span })
            }
            None => Ok(()),
        })
    }

    /// The type parameters that the declarations of the program view, themselves or through the
    /// declarations that they hand them on to. They say what every instance views, so none is
    /// built: a declaration that names itself with a larger type has instances without end.
    fn viewed_parameters(&self) -> ViewedParameters<'_> {
        let mut viewed = ViewedParameters::new();
        loop {
            let mut found = false;
            for (declaration, shape) in &self.types {
                for part in stored_parts(&shape.storage) {
                    let mut places = Vec::new();
                    viewed_by(part, shape, &viewed, &mut places);
                    let known = viewed.entry(declaration).or_default();
                    for place in places {
                        found |= known.insert(place);
                    }
                }
            }
            if !found {
                return viewed;
            }
        }
    }

    /// The view of a scalar that a value of `type_name` holds.
    fn scalar_view_in(
        &self,
        type_name: &TypeName,
        viewed: &ViewedParameters<'_>,
    ) -> Option<ScalarViewTypeError> {
        if type_name.reference_role == Some(Role::Abs) && is_scalar(type_name) {
            return Some(ScalarViewTypeError::Argument { type_name: type_name.name.clone() });
        }
        let key = declaration_key(type_name);
        let places = viewed.get(key.as_str());
        let given = type_name.arguments.iter().enumerate().find(|(place, argument)| {
            places.is_some_and(|places| places.contains(place)) && is_scalar(argument)
        });
        if let Some((place, argument)) = given {
            return Some(ScalarViewTypeError::Instantiation {
                declaration: type_name.name.clone(),
                parameter: self.types[key.as_str()].parameters[place].name.clone(),
                type_name: argument.name.clone(),
            });
        }
        type_name.arguments.iter().find_map(|argument| self.scalar_view_in(argument, viewed))
    }
}

fn stored_parts(storage: &Storage) -> impl Iterator<Item = &TypeName> {
    let parts = match storage {
        Storage::Fields { parts, .. } => vec![parts],
        Storage::Variants(variants) => variants.iter().collect(),
    };
    parts.into_iter().flatten()
}

/// Adds to `places` the type parameters of the declaration `shape` that its part `part` views.
fn viewed_by(
    part: &TypeName,
    shape: &TypeShape,
    viewed: &ViewedParameters<'_>,
    places: &mut Vec<usize>,
) {
    if part.reference_role == Some(Role::Abs) {
        places.extend(parameter_place(part, &shape.parameters));
    }
    let held = viewed.get(declaration_key(part).as_str());
    for (place, argument) in part.arguments.iter().enumerate() {
        if held.is_some_and(|held| held.contains(&place)) {
            places.extend(parameter_place(argument, &shape.parameters));
        }
        viewed_by(argument, shape, viewed, places);
    }
}

/// The place in `parameters` of the type parameter that `type_name` is, if it is one.
fn parameter_place(type_name: &TypeName, parameters: &[GenericParam]) -> Option<usize> {
    let is_parameter =
        type_name.resolved_identity().is_some_and(DeclarationIdentity::is_type_parameter);
    parameters.iter().position(|parameter| is_parameter && parameter.name == type_name.name)
}

fn is_scalar(type_name: &TypeName) -> bool {
    let scalar = matches!(type_name.name.as_str(), "Int" | "Bool")
        || primitive_type(&type_name.name).is_some();
    scalar && type_name.arguments.is_empty()
}
