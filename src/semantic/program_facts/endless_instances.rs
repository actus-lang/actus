//! REQ-TYPE-0037: a program has a finite number of verbs. A call of a generic
//! verb is an action whose participants have known types, so it makes an
//! instance of the verb for them. A verb that calls itself again, through any
//! number of verbs, with a type that holds its own type parameter makes one
//! more instance with each of them.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{DeclarationIdentity, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::errors::{EndlessInstances, SemanticError, SemanticErrorKind};

use super::program::{BodyPlace, ProgramFacts};
use super::unit_facts::Call;
use crate::semantic::resolutions::Callee;
use crate::semantic::types::canonical_type_name;

/// A type parameter of a generic verb, by its place in the list.
type Parameter = (BodyPlace, usize);

/// A call in a generic verb that gives the type parameter `to` of the verb it
/// calls a type that names the type parameter `from` of its own.
struct Gift {
    from: Parameter,
    to: Parameter,
    /// The type that is given, when it holds the type parameter and is not
    /// the parameter itself.
    grown: Option<String>,
    verb: String,
    span: SourceSpan,
}

impl ProgramFacts<'_> {
    /// REQ-TYPE-0037: rejects, with `E1171`, a call in a generic verb of the
    /// program whose instances have no end. A type parameter that is given on
    /// from call to call and comes back to where it started, and on the way is
    /// held in a larger type, is larger each time; the instances of every
    /// other program come to an end.
    pub(super) fn reject_endless_instances(&self) -> Result<(), SemanticError> {
        let gifts = self.gifts();
        let mut given: BTreeMap<Parameter, Vec<Parameter>> = BTreeMap::new();
        for gift in &gifts {
            given.entry(gift.from).or_default().push(gift.to);
        }
        for gift in &gifts {
            let Some(grown) = &gift.grown else { continue };
            if comes_back(gift, &given) {
                let parameter = &self.body(gift.from.0).parameters[gift.from.1];
                let endless = Box::new(EndlessInstances {
                    verb: gift.verb.clone(),
                    type_name: grown.clone(),
                    parameter: parameter.name.clone(),
                });
                let kind = SemanticErrorKind::EndlessInstances(endless);
                return Err(SemanticError { kind, span: gift.span });
            }
        }
        Ok(())
    }

    /// What the generic verbs that the program calls give to one another, in
    /// the order they are reached.
    fn gifts(&self) -> Vec<Gift> {
        let mut gifts = Vec::new();
        let mut reached = BTreeSet::new();
        let mut open = self.plain_bodies().collect::<Vec<_>>();
        while let Some(place) = open.pop() {
            for call in &self.body(place).calls {
                let Callee::Callable(id) = &call.callee else { continue };
                let Some(called) = self.body_of(id) else { continue };
                if self.body(called).parameters.is_empty() {
                    continue;
                }
                self.add_gifts(place, call, called, &mut gifts);
                if reached.insert(called) {
                    open.push(called);
                }
            }
        }
        gifts
    }

    fn add_gifts(&self, place: BodyPlace, call: &Call, called: BodyPlace, gifts: &mut Vec<Gift>) {
        for (index, argument) in call.arguments.iter().enumerate() {
            for (from, parameter) in self.body(place).parameters.iter().enumerate() {
                if !names(argument, &parameter.name) {
                    continue;
                }
                let itself = argument.arguments.is_empty();
                gifts.push(Gift {
                    from: (place, from),
                    to: (called, index),
                    grown: (!itself).then(|| canonical_type_name(argument)),
                    verb: call.spelling.clone(),
                    span: call.span,
                });
            }
        }
    }
}

/// Whether what `gift` gives is given on until it is given to `gift` again.
fn comes_back(gift: &Gift, given: &BTreeMap<Parameter, Vec<Parameter>>) -> bool {
    let mut reached = BTreeSet::new();
    let mut open = vec![gift.to];
    while let Some(parameter) = open.pop() {
        if parameter == gift.from {
            return true;
        }
        if reached.insert(parameter) {
            open.extend(given.get(&parameter).into_iter().flatten());
        }
    }
    false
}

/// Whether `type_name` is or holds the type parameter `parameter` of the verb it is written in.
fn names(type_name: &TypeName, parameter: &str) -> bool {
    let is_parameter =
        type_name.resolved_identity().is_some_and(DeclarationIdentity::is_type_parameter);
    (is_parameter && type_name.name == parameter)
        || type_name.arguments.iter().any(|argument| names(argument, parameter))
}
