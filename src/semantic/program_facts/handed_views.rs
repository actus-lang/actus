//! REQ-OWN-0129: a participant that is only observed cannot be handed to a new owner. A generic verb
//! hands on what its type parameters name, and a call in any unit gives them their types.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{Role, TypeName};
use crate::semantic::analyzer::canonical_type_name;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

use super::parameter_uses::parameter_place;
use super::program::{BodyPlace, ProgramFacts};
use super::unit_facts::{Call, Callee};

/// The places of the type parameters whose participant each generic verb hands to a new owner,
/// itself or through another generic verb.
type HandedPlaces = BTreeMap<BodyPlace, BTreeSet<usize>>;

impl ProgramFacts<'_> {
    /// Rejects, with `E1025`, a call that gives a view for a type parameter whose participant the
    /// called verb hands to a new owner.
    /// REQ-OWN-0129
    pub(super) fn reject_handed_views(&self) -> Result<(), SemanticError> {
        let handed = self.handed_places();
        for place in self.places() {
            for call in &self.body(place).calls {
                let views = self.handed_arguments(place, call, &handed);
                let is_view = |(_, given): &(usize, &TypeName)| is_view(given);
                if let Some((parameter, given)) = views.into_iter().find(is_view) {
                    return Err(self.handed_view(place, call, parameter, given));
                }
            }
        }
        Ok(())
    }

    fn handed_places(&self) -> HandedPlaces {
        let own = |place| (place, self.body(place).handed.iter().copied().collect());
        let mut handed = self.places().map(own).collect::<HandedPlaces>();
        loop {
            let mut found = Vec::new();
            for place in self.places() {
                let body = self.body(place);
                for call in &body.calls {
                    let given = self.handed_arguments(place, call, &handed).into_iter();
                    let handed_on = given
                        .filter(|(_, given)| !is_view(given))
                        .filter_map(|(_, given)| parameter_place(given, &body.parameters));
                    found.extend(handed_on.map(|parameter| (place, parameter)));
                }
            }
            let mut grew = false;
            for (place, parameter) in found {
                grew |= handed.entry(place).or_default().insert(parameter);
            }
            if !grew {
                return handed;
            }
        }
    }

    /// The type arguments that `call` of the body at `caller` gives for what the called verb hands
    /// to a new owner, each with its place.
    fn handed_arguments<'c>(
        &self,
        caller: BodyPlace,
        call: &'c Call,
        handed: &HandedPlaces,
    ) -> Vec<(usize, &'c TypeName)> {
        let Some(places) = self.called_verb(caller, call).and_then(|verb| handed.get(&verb)) else {
            return Vec::new();
        };
        let arguments = call.arguments.iter().enumerate();
        arguments.filter(|(place, _)| places.contains(place)).collect()
    }

    /// The verb that `call` of the body at `caller` names. A role method has no type parameters.
    fn called_verb(&self, caller: BodyPlace, call: &Call) -> Option<BodyPlace> {
        match &call.callee {
            Callee::Body(id) => self.called_body(caller.unit, id),
            Callee::Method { .. } => None,
        }
    }

    fn handed_view(
        &self,
        caller: BodyPlace,
        call: &Call,
        parameter: usize,
        given: &TypeName,
    ) -> SemanticError {
        let verb = self.called_verb(caller, call).expect("the call names a generic verb");
        let owned = TypeName { reference_role: None, ..given.clone() };
        SemanticError {
            kind: SemanticErrorKind::TypeMismatch {
                callee: call.spelling.clone(),
                parameter: self.body(verb).parameters[parameter].name.clone(),
                expected: canonical_type_name(&owned),
                found: canonical_type_name(given),
            },
            span: call.span,
        }
    }
}

fn is_view(type_name: &TypeName) -> bool {
    type_name.reference_role == Some(Role::Abs)
}
