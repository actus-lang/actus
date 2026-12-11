//! REQ-EFF-0006: the calls of a verb with a recursion contract, in every unit of the program
//! (ADR-0149). A path of calls that returns to a verb on it has no longest form, so `meta bounded`,
//! `meta stack_limit` and `meta realtime` cannot be proved of the verb that takes it.

use crate::lexer::SourceSpan;
use crate::semantic::errors::{RealtimeError, SemanticError, SemanticErrorKind};

use super::program::{Entered, Frame, ProgramFacts, Step};
use super::unit_facts::PathContract;

impl ProgramFacts<'_> {
    /// Rejects, with `E1130`, `E1858` or `E1129`, a verb or a performed method with a recursion
    /// contract that reaches a recursive path, at the action of its body that the path begins
    /// with.
    /// REQ-EFF-0006
    pub(super) fn reject_recursive_paths(&self) -> Result<(), SemanticError> {
        let contracts = [PathContract::Bounded, PathContract::StackLimit, PathContract::Realtime];
        for contract in contracts {
            let mut finished = Entered::new();
            for place in self.places() {
                if !self.body(place).path_contracts.contains(&contract) {
                    continue;
                }
                let start = Frame::plain(place);
                let mut active = Entered::from([start.key()]);
                for step in self.entered_from(&start) {
                    if self.recurses(&step, &mut active, &mut finished) {
                        return Err(recursive_path(contract, step.span));
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether the path that `active` holds returns to a body on it after `step`. What `finished`
    /// holds leads to no recursion.
    fn recurses(&self, step: &Step, active: &mut Entered, finished: &mut Entered) -> bool {
        let key = step.frame.key();
        if finished.contains(&key) {
            return false;
        }
        if !active.insert(key.clone()) {
            return true;
        }
        let recurses = self
            .entered_from(&step.frame)
            .iter()
            .any(|next| self.recurses(next, &mut *active, &mut *finished));
        active.remove(&key);
        finished.insert(key);
        recurses
    }
}

fn recursive_path(contract: PathContract, span: SourceSpan) -> SemanticError {
    let kind = match contract {
        PathContract::Bounded => SemanticErrorKind::BoundedBudgetExceeded {
            dimension: "max_call_depth".to_owned(),
            limit: 0,
            required: "recursive call path".to_owned(),
        },
        PathContract::StackLimit => SemanticErrorKind::StackLimitRecursion,
        PathContract::Realtime => SemanticErrorKind::Realtime(RealtimeError::UnboundedRecursion),
    };
    SemanticError { kind, span }
}
