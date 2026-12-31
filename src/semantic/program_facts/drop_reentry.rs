//! REQ-CLEAN-0052, REQ-CLEAN-0086: a drop contract is the last action of its
//! owner, and an owner of the same type that ends inside that action starts it
//! again (ADR-0125, ADR-0149). The check follows every release the contract
//! starts, in whichever unit of the program: those of its own body, of the
//! verbs it reaches and of the drop contracts of the values those releases
//! end. A generic verb is entered with the type arguments of the call that
//! reaches it (BUG-0229).

use std::collections::BTreeMap;

use crate::ast::{Role, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

use super::program::{
    BodyPlace, Entered, Frame, ProgramFacts, Seen, Step, search, substitution_of,
};
use super::unit_facts::{DropContract, Release, declaration_key, identity_key};
use crate::semantic::types::canonical_type_name;

impl ProgramFacts<'_> {
    /// REQ-CLEAN-0052, REQ-CLEAN-0086, REQ-DIAG-0026, BUG-0208: rejects, with
    /// `E1157`, a drop contract of the program whose releases run the same
    /// contract again, at the place in the contract that creates or receives
    /// the owner. Units are searched in their order and contracts in the order
    /// of their declarations.
    pub(super) fn reject_reentered_drop_contracts(&self) -> Result<(), SemanticError> {
        let contracts = self.units.iter().flat_map(|unit| &unit.contracts);
        contracts.into_iter().try_for_each(|contract| self.check_contract(contract))
    }

    /// Rejects the drop contract `contract` when one of its releases, a verb
    /// it calls or the contract of a value it releases ends a value of its type.
    fn check_contract(&self, contract: &DropContract) -> Result<(), SemanticError> {
        let target = contract.target.as_str();
        let error = |span, place: String| SemanticError {
            kind: SemanticErrorKind::ReenteredDropContract(contract.spelling.clone(), place),
            span,
        };
        let start = Frame::plain(self.contracts[target]);
        let mut entered = Entered::from([start.key()]);
        for release in &self.body(start.place).releases {
            let walked = self.walk(&release.type_name);
            if walked.contains_key(target) {
                return Err(error(release.span, holder_place(release, target)));
            }
            for step in self.contract_steps(&walked, release.span) {
                if let Some(place) = self.path_to(step, target, &mut entered) {
                    return Err(error(release.span, place));
                }
            }
        }
        for step in self.calls(&start) {
            let span = step.span;
            if let Some(place) = self.path_to(step, target, &mut entered) {
                return Err(error(span, place));
            }
        }
        Ok(())
    }

    /// REQ-DIAG-0026: how the message names the way from a contract that
    /// begins with `step` and ends a value of `target`: the first step, and
    /// each later one that enters another unit; `None` when it ends none.
    fn path_to(&self, step: Step, target: &str, entered: &mut Entered) -> Option<String> {
        let mut look = |frame: &Frame| self.ends_in(frame, target);
        let (way, ()) = search(step, entered, &mut look)?;
        let [first, later @ ..] = way.as_slice() else { return None };
        let mut unit = first.frame.place.unit;
        let mut place = format!("through {}", first.name);
        for step in later {
            if step.frame.place.unit != unit {
                place = format!("{place}, then {}", step.name);
                unit = step.frame.place.unit;
            }
        }
        Some(place)
    }

    /// Whether the body of `frame` ends a value of `target` itself, and if it
    /// does not, the verbs it calls and the contracts of the values it ends.
    fn ends_in(&self, frame: &Frame, target: &str) -> Seen<()> {
        let mut steps = Vec::new();
        for release in &self.body(frame.place).releases {
            let walked = self.walk(&frame.read(&release.type_name));
            if walked.contains_key(target) {
                return Seen::Found(());
            }
            steps.extend(self.contract_steps(&walked, release.span));
        }
        steps.extend(self.calls(frame));
        Seen::Next(steps)
    }

    /// The bodies that an action of `frame` enters: the verbs it calls, and the drop contracts
    /// of the values that end in it.
    pub(super) fn entered_from(&self, frame: &Frame) -> Vec<Step> {
        let mut steps = self.calls(frame);
        for release in &self.body(frame.place).releases {
            let walked = self.walk(&frame.read(&release.type_name));
            steps.extend(self.contract_steps(&walked, release.span));
        }
        steps
    }

    /// The drop contracts that the release of the `walked` types runs.
    fn contract_steps(&self, walked: &BTreeMap<String, String>, span: SourceSpan) -> Vec<Step> {
        self.contracts_of(walked)
            .into_iter()
            .map(|(spelling, place)| Step {
                frame: Frame::plain(place),
                name: format!("the drop contract of `{spelling}`"),
                span,
            })
            .collect()
    }

    /// The drop contracts among the types `walked`, each with the type as a message shows it.
    fn contracts_of(&self, walked: &BTreeMap<String, String>) -> Vec<(String, BodyPlace)> {
        let mut contracts = walked
            .iter()
            .filter_map(|(key, name)| Some((name.clone(), *self.contracts.get(key.as_str())?)))
            .collect::<Vec<_>>();
        contracts.sort_unstable();
        contracts
    }

    /// The drop contracts that the end of the values `ended` runs, each with the type that it is
    /// performed for, in the order of the names of the types.
    /// REQ-EFF-0013
    pub(super) fn contracts_run_by(
        &self,
        ended: impl IntoIterator<Item = TypeName>,
    ) -> Vec<(String, BodyPlace)> {
        let mut walked = BTreeMap::new();
        ended.into_iter().for_each(|ended| self.release_walk(&ended, &mut walked));
        self.contracts_of(&walked)
    }

    fn walk(&self, type_name: &TypeName) -> BTreeMap<String, String> {
        let mut walked = BTreeMap::new();
        self.release_walk(type_name, &mut walked);
        walked
    }

    /// The types whose values the release of a value of `type_name` ends
    /// (ADR-0125, "Cleanup of a value"), by identity key, each with the
    /// spelling a message shows: the value and what it holds, recursively. A
    /// struct holds its owned fields and an enum the payloads of its variants,
    /// read with the type's own arguments in place of its parameters, so an
    /// argument that no field has the type of is held by none. A type of the
    /// language holds its type arguments: an array its elements, an `Option`
    /// its payload. A view holds nothing (REQ-CLEAN-0092). A type parameter
    /// names no declaration, so one spelled like a program type is never taken
    /// for it (ADR-0108, BUG-0223).
    fn release_walk(&self, type_name: &TypeName, walked: &mut BTreeMap<String, String>) {
        if matches!(type_name.reference_role, Some(Role::Abs | Role::Ins))
            || walked.insert(identity_key(type_name), canonical_type_name(type_name)).is_some()
        {
            return;
        }
        let Some(shape) = self.types.get(declaration_key(type_name).as_str()) else {
            type_name.arguments.iter().for_each(|held| self.release_walk(held, walked));
            return;
        };
        let substitution = substitution_of(type_name, &shape.parameters);
        for part in &shape.parts {
            self.release_walk(&substitution.apply(part), walked);
        }
    }
}

/// How the message names the owner `release` that holds a value of the type
/// whose identity key is `target`.
fn holder_place(release: &Release, target: &str) -> String {
    let holder = canonical_type_name(&release.type_name);
    match (&release.binding, identity_key(&release.type_name) == target) {
        (Some(name), true) => format!("in `{name}`"),
        (Some(name), false) => format!("inside `{name}`, a `{holder}`"),
        (None, true) => "in a value that no binding receives".to_owned(),
        (None, false) => format!("inside a `{holder}` that no binding receives"),
    }
}
