//! What `meta stack_limit` asks of the calls of a unit (ADR-0103). The stack of a verb holds the
//! frames of every verb that it calls, so a body that nobody of the unit can read counts by its
//! own claim, and a method of a role by the performances that the unit has.

use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::resolutions::{CallableId, Callee};

use super::program::{Entered, Frame, ProgramFacts, Seen, Step, search};
use super::unit_facts::{Call, PathContract, UnclaimedVerb, UnitFacts};

/// Rejects a verb or a performed method of `unit` with `meta stack_limit` that reaches a verb of
/// C (`E1861`) or of another module (`E1864`) without a claim, or a method of a role that no type
/// of the unit performs (`E1862`).
/// REQ-EFF-0012
pub(crate) fn check_stack_claims(unit: &UnitFacts) -> Result<(), SemanticError> {
    let units = [unit];
    let program = ProgramFacts::of(&units);
    program.reject_calls_of_claims(&|_, call| missing_claim(&unit.unclaimed, call))?;
    program.reject_calls_of_claims(&|frame, call| program.open_dispatch(frame, call))
}

impl ProgramFacts<'_> {
    /// Rejects what `fault` finds in a call that a body with `meta stack_limit` leads to.
    fn reject_calls_of_claims(
        &self,
        fault: &dyn Fn(&Frame, &Call) -> Option<SemanticErrorKind>,
    ) -> Result<(), SemanticError> {
        let mut look = |frame: &Frame| {
            let calls = &self.body(frame.place).calls;
            let found = calls.iter().find_map(|call| {
                fault(frame, call).map(|kind| SemanticError { kind, span: call.span })
            });
            found.map_or_else(|| Seen::Next(self.calls(frame)), Seen::Found)
        };
        for place in self.places() {
            let body = self.body(place);
            if !body.path_contracts.contains(&PathContract::StackLimit) {
                continue;
            }
            let start = Step {
                frame: Frame::plain(place),
                name: String::new(),
                span: crate::lexer::SourceSpan::new(0, 0),
            };
            if let Some((_, error)) = search(start, &mut Entered::new(), &mut look) {
                return Err(error);
            }
        }
        Ok(())
    }

    /// The fault of a method of a role, called from `frame`, that no type of the unit performs.
    fn open_dispatch(&self, frame: &Frame, call: &Call) -> Option<SemanticErrorKind> {
        let method = match &call.callee {
            Callee::Callable(CallableId::Performed { method, .. })
            | Callee::Bound { method, .. }
            | Callee::Dynamic { method } => method,
            Callee::Callable(CallableId::Verb { .. }) | Callee::Language(_) => return None,
        };
        self.call_steps(frame, call)
            .is_empty()
            .then(|| SemanticErrorKind::OpenStackLimitDispatch { method: method.name.clone() })
    }
}

fn missing_claim(unclaimed: &[UnclaimedVerb], call: &Call) -> Option<SemanticErrorKind> {
    let Callee::Callable(CallableId::Verb { verb: called, .. }) = &call.callee else { return None };
    let is_called =
        |one: &&UnclaimedVerb| matches!(&one.id, CallableId::Verb { verb, .. } if verb == called);
    let callee = call.spelling.clone();
    let verb = unclaimed.iter().find(is_called)?;
    Some(match verb.native {
        true => SemanticErrorKind::MissingStackLimitClaim { callee },
        false => SemanticErrorKind::MissingImportedStackLimitClaim { callee },
    })
}
