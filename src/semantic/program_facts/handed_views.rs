//! REQ-OWN-0129: a participant that is only observed cannot be owned, dropped or lent. A generic verb
//! does that with what its type parameters name, and a call in any unit gives them their types.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{Role, TypeName};
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

use super::parameter_uses::parameter_place;
use super::program::{BodyPlace, ProgramFacts};
use super::unit_facts::{Call, Callee};
use crate::semantic::types::canonical_type_name;

/// The places of the type parameters whose participant each generic verb owns or lends with `ins`,
/// itself or through another generic verb.
type OwnedPlaces = BTreeMap<BodyPlace, BTreeSet<usize>>;

impl ProgramFacts<'_> {
    /// Rejects, with `E1025`, a call that gives a view for a type parameter whose participant the
    /// called verb owns or lends with `ins`.
    /// REQ-OWN-0129
    pub(super) fn reject_handed_views(&self) -> Result<(), SemanticError> {
        let owned = self.owned_places();
        for place in self.places() {
            for call in &self.body(place).calls {
                let views = self.owned_arguments(place, call, &owned);
                let is_view = |(_, given): &(usize, &TypeName)| is_view(given);
                if let Some((parameter, given)) = views.into_iter().find(is_view) {
                    return Err(self.handed_view(place, call, parameter, given));
                }
            }
        }
        Ok(())
    }

    fn owned_places(&self) -> OwnedPlaces {
        let own = |place| (place, self.body(place).owned.iter().copied().collect());
        let mut owned = self.places().map(own).collect::<OwnedPlaces>();
        loop {
            let mut found = Vec::new();
            for place in self.places() {
                let body = self.body(place);
                for call in &body.calls {
                    let given = self.owned_arguments(place, call, &owned).into_iter();
                    let handed_on = given
                        .filter(|(_, given)| !is_view(given))
                        .filter_map(|(_, given)| parameter_place(given, &body.parameters));
                    found.extend(handed_on.map(|parameter| (place, parameter)));
                }
            }
            let mut grew = false;
            for (place, parameter) in found {
                grew |= owned.entry(place).or_default().insert(parameter);
            }
            if !grew {
                return owned;
            }
        }
    }

    /// The type arguments that `call` of the body at `caller` gives for what the called verb owns
    /// or lends with `ins`, each with its place.
    fn owned_arguments<'c>(
        &self,
        caller: BodyPlace,
        call: &'c Call,
        owned: &OwnedPlaces,
    ) -> Vec<(usize, &'c TypeName)> {
        let Some(places) = self.called_verb(caller, call).and_then(|verb| owned.get(&verb)) else {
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
        let expected = TypeName { reference_role: None, ..given.clone() };
        SemanticError {
            kind: SemanticErrorKind::TypeMismatch {
                callee: call.spelling.clone(),
                parameter: self.body(verb).parameters[parameter].name.clone(),
                expected: canonical_type_name(&expected),
                found: canonical_type_name(given),
            },
            span: call.span,
        }
    }
}

fn is_view(type_name: &TypeName) -> bool {
    type_name.reference_role == Some(Role::Abs)
}
