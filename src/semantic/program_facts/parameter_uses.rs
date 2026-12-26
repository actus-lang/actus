//! What the declarations of a program do with their type parameters. They say what every
//! instance does, so none is built: a declaration that names itself with a larger type has
//! instances without end.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{DeclarationIdentity, GenericParam, TypeName};

use super::program::ProgramFacts;
use super::unit_facts::{Storage, TypeShape, declaration_key};

/// The type parameters that are used in one way, by declaration key and place in the list.
pub(super) type ParameterUses<'a> = BTreeMap<&'a str, BTreeSet<usize>>;

/// The type that a part uses in the way that is searched for, when it does.
pub(super) type PartUse = dyn Fn(&TypeName) -> Option<&TypeName>;

impl ProgramFacts<'_> {
    /// The type parameters that the declarations of the program use as `part_use` says,
    /// themselves or through the declarations that they hand them on to.
    pub(super) fn parameter_uses(&self, part_use: &PartUse) -> ParameterUses<'_> {
        let mut uses = ParameterUses::new();
        loop {
            let mut found = false;
            for (declaration, shape) in &self.types {
                for part in stored_parts(&shape.storage) {
                    let mut places = Vec::new();
                    add_used(part, shape, part_use, &uses, &mut places);
                    let known = uses.entry(declaration).or_default();
                    for place in places {
                        found |= known.insert(place);
                    }
                }
            }
            if !found {
                return uses;
            }
        }
    }

    /// The name of the parameter at `place` of the declaration that `type_name` names.
    pub(super) fn parameter_name(&self, type_name: &TypeName, place: usize) -> String {
        self.types[declaration_key(type_name).as_str()].parameters[place].name.clone()
    }
}

fn stored_parts(storage: &Storage) -> impl Iterator<Item = &TypeName> {
    let parts = match storage {
        Storage::Fields { parts, .. } => vec![parts],
        Storage::Variants(variants) => variants.iter().collect(),
    };
    parts.into_iter().flatten()
}

/// Adds to `places` the type parameters of the declaration `shape` that its part `part` uses.
fn add_used(
    part: &TypeName,
    shape: &TypeShape,
    part_use: &PartUse,
    uses: &ParameterUses<'_>,
    places: &mut Vec<usize>,
) {
    places.extend(part_use(part).and_then(|used| parameter_place(used, &shape.parameters)));
    let used = uses.get(declaration_key(part).as_str());
    for (place, argument) in part.arguments.iter().enumerate() {
        if used.is_some_and(|used| used.contains(&place)) {
            places.extend(parameter_place(argument, &shape.parameters));
        }
        add_used(argument, shape, part_use, uses, places);
    }
}

/// The place in `parameters` of the type parameter that `type_name` is, if it is one.
pub(super) fn parameter_place(type_name: &TypeName, parameters: &[GenericParam]) -> Option<usize> {
    let is_parameter =
        type_name.resolved_identity().is_some_and(DeclarationIdentity::is_type_parameter);
    parameters.iter().position(|parameter| is_parameter && parameter.name == type_name.name)
}
