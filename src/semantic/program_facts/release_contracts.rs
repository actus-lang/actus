//! REQ-EFF-0013: a release that runs a drop contract counts as a call of it in every contract of
//! the verb (ADR-0091, ADR-0095). The owner acts for the last time where it ends, and the verb that
//! it ends in is the one that makes it act, as if it had written the call.
//!
//! A drop contract is performed in the module of its type or of the program, so the verb and the
//! contract can lie in two units, and the check reads the whole program. A generic verb is judged
//! as it is written and once for each instance: what the release of a type parameter runs is known
//! at the call that gives the type.

use std::collections::BTreeMap;

use crate::ast::{BoundedContract, Role, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::errors::{
    EndedValue, ReleaseFault, ReleasedContract, ReleasesBeyondBudget, SemanticError,
    SemanticErrorKind,
};

use super::budget::{Cost, EndedInScopes};
use super::program::{BodyPlace, Entered, Frame, ProgramFacts, Seen, search, substitution_of};
use super::type_sizes::count;
use super::unit_facts::{
    Body, BodyContracts, Release, ReleaseEnd, Storage, declaration_key, identity_key,
};

impl ProgramFacts<'_> {
    /// Rejects a body whose contracts do not allow a drop contract that one of its releases runs,
    /// with the code of a call that they do not allow.
    /// REQ-EFF-0013
    pub(super) fn reject_releases_beyond_contracts(&self) -> Result<(), SemanticError> {
        if self.contracts.is_empty() {
            return Ok(());
        }
        let mut costs = EndCosts { program: self, known: BTreeMap::new() };
        for place in self.places() {
            self.check_releases(&Frame::plain(place), None, &mut costs)?;
        }
        let mut entered = Entered::new();
        for step in self.plain_bodies().flat_map(|place| self.calls(&Frame::plain(place))) {
            let given = step.span;
            let mut look = |frame: &Frame| {
                if self.body(frame.place).parameters.is_empty() {
                    return Seen::Next(Vec::new());
                }
                match self.check_releases(frame, Some(given), &mut costs) {
                    Err(error) => Seen::Found(error),
                    Ok(()) => Seen::Next(self.calls(frame)),
                }
            };
            if let Some((_, error)) = search(step, &mut entered, &mut look) {
                return Err(error);
            }
        }
        Ok(())
    }

    /// The releases of the body of `frame` against its contracts. `given` is the call that gives an
    /// instance its types: what a release of the instance runs is reported there.
    fn check_releases(
        &self,
        frame: &Frame,
        given: Option<SourceSpan>,
        costs: &mut EndCosts<'_>,
    ) -> Result<(), SemanticError> {
        let body = self.body(frame.place);
        for release in &body.releases {
            let ended = release.exits.iter().flatten().map(|ended| frame.read(ended));
            for (type_name, contract) in self.contracts_run_by(ended) {
                let Some(fault) = fault_of(&body.contracts, &self.body(contract).contracts) else {
                    continue;
                };
                let released =
                    ReleasedContract { type_name, ended: ended_value(frame, release), fault };
                let kind = SemanticErrorKind::ReleasedContract(Box::new(released));
                return Err(SemanticError { kind, span: given.unwrap_or(place_of(release)) });
            }
        }
        match &body.contracts.bounded {
            Some(contract) => self.check_budget((frame, body), contract, given, costs),
            None => Ok(()),
        }
    }

    /// What the body of `frame` costs with its releases, against its contract `contract`.
    fn check_budget(
        &self,
        (frame, body): (&Frame, &Body),
        contract: &BoundedContract,
        given: Option<SourceSpan>,
        costs: &mut EndCosts<'_>,
    ) -> Result<(), SemanticError> {
        let plan = body.budget.as_ref().expect("a body with a bounded contract has its plan");
        let mut ended = EndedInScopes::new();
        for release in &body.releases {
            let cost = release.exits.iter().fold(Cost::NONE, |cost, values| {
                let values = values.iter().map(|value| costs.of_end(&frame.read(value)));
                cost.or(values.fold(Cost::NONE, Cost::then))
            });
            let scope = match release.end {
                ReleaseEnd::Scope(scope) => scope,
                ReleaseEnd::Action(place) => plan
                    .scope_at(place)
                    .expect("internal compiler error: an action lies in no scope of its body"),
            };
            let in_scope = ended.entry(scope).or_insert(Cost::NONE);
            *in_scope = in_scope.then(cost);
        }
        let cost = plan.cost_with(&mut ended);
        assert!(
            ended.is_empty(),
            "internal compiler error: a release lies in no scope of its body"
        );
        let Some((dimension, limit, required)) = cost.beyond(contract) else { return Ok(()) };
        let beyond = ReleasesBeyondBudget { dimension, limit, required };
        let kind = SemanticErrorKind::ReleasesBeyondBudget(beyond);
        Err(SemanticError { kind, span: given.unwrap_or(body.span) })
    }
}

/// The value that `release` ends in the body of `frame`, as a message names it.
fn ended_value(frame: &Frame, release: &Release) -> EndedValue {
    match (frame.verb(), &release.binding) {
        (Some(verb), _) => EndedValue::Instance(verb.to_owned()),
        (None, Some(name)) => EndedValue::Binding(name.clone()),
        (None, None) => EndedValue::Temporary,
    }
}

/// The place that a message points at: the action that ends the value, or for a value that ends
/// with its scope the place that creates or receives it.
fn place_of(release: &Release) -> SourceSpan {
    match release.end {
        ReleaseEnd::Scope(_) => release.span,
        ReleaseEnd::Action(action) => action,
    }
}

/// The first promise of `verb` that a run of the drop contract `run` breaks.
/// REQ-EFF-0004, REQ-EFF-0013
fn fault_of(verb: &BodyContracts, run: &BodyContracts) -> Option<ReleaseFault> {
    let effect = run.effects.iter().find_map(|effect| {
        if verb.realtime {
            Some(ReleaseFault::RealtimeEffect(*effect))
        } else if verb.deterministic && effect.is_nondeterministic() {
            Some(ReleaseFault::NondeterministicEffect(*effect))
        } else {
            (!verb.effects.contains(effect)).then_some(ReleaseFault::UndeclaredEffect(*effect))
        }
    });
    effect
        .or_else(|| {
            let missing = run.capabilities.iter().find(|one| !verb.capabilities.contains(one));
            missing.map(|capability| ReleaseFault::UndeclaredCapability(*capability))
        })
        .or_else(|| {
            let limits = verb.bounded.as_ref()?;
            let Some(declared) = &run.bounded else { return Some(ReleaseFault::Unbounded) };
            let undeclared =
                |limit: &Option<u32>, declared: &Option<u32>| limit.is_some() && declared.is_none();
            if undeclared(&limits.max_calls, &declared.max_calls) {
                Some(ReleaseFault::UndeclaredLimit("max_calls"))
            } else if undeclared(&limits.max_call_depth, &declared.max_call_depth) {
                Some(ReleaseFault::UndeclaredLimit("max_call_depth"))
            } else {
                None
            }
        })
}

/// What the end of a value costs, by the type of the value.
struct EndCosts<'a> {
    program: &'a ProgramFacts<'a>,
    /// The costs that are known, by identity key.
    known: BTreeMap<String, Cost>,
}

impl EndCosts<'_> {
    /// The cost of the end of a value of `type_name`: one call of its drop contract, if it has one,
    /// and then the end of each part that it owns. Of the variants of an enum one holds a value, so
    /// the most that one of them costs counts; an array ends every element. What the language does
    /// itself, to free the bytes of a `Buffer` or the block of a box, is no call.
    /// REQ-EFF-0010, REQ-EFF-0013
    fn of_end(&mut self, type_name: &TypeName) -> Cost {
        if matches!(type_name.reference_role, Some(Role::Abs | Role::Ins)) {
            return Cost::NONE;
        }
        let key = identity_key(type_name);
        if let Some(cost) = self.known.get(&key) {
            return *cost;
        }
        // A type that holds itself was rejected, so no part asks for this again.
        self.known.insert(key.clone(), Cost::UNKNOWN);
        let own = self.program.contracts.get(key.as_str()).map(|place| self.of_contract(*place));
        let cost = own.unwrap_or(Cost::NONE).then(self.of_parts(type_name));
        self.known.insert(key, cost);
        cost
    }

    fn of_contract(&self, place: BodyPlace) -> Cost {
        let contracts = &self.program.body(place).contracts;
        Cost::of_callee(&contracts.effects, contracts.bounded.as_ref())
    }

    fn of_parts(&mut self, type_name: &TypeName) -> Cost {
        let Some(shape) = self.program.types.get(declaration_key(type_name).as_str()) else {
            return self.of_language_parts(type_name);
        };
        let given = substitution_of(type_name, &shape.parameters);
        let mut all = |parts: &[TypeName]| {
            parts.iter().fold(Cost::NONE, |cost, part| cost.then(self.of_end(&given.apply(part))))
        };
        match &shape.storage {
            Storage::Fields { .. } => all(&shape.parts),
            Storage::Variants(variants) => {
                variants.iter().fold(Cost::NONE, |cost, payload| cost.or(all(payload)))
            }
        }
    }

    /// The parts of a value of a type of the language: the elements of an array, the one payload
    /// of an `Option` or a `Result`, the contents of a box.
    fn of_language_parts(&mut self, type_name: &TypeName) -> Cost {
        let arguments = type_name.arguments.as_slice();
        match (type_name.name.as_str(), arguments) {
            ("Array", [element, elements]) => {
                let elements = u64::try_from(count(elements)).ok();
                self.of_end(element).times(elements)
            }
            _ => arguments.iter().fold(Cost::NONE, |cost, held| cost.or(self.of_end(held))),
        }
    }
}
