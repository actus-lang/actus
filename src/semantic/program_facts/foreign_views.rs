//! REQ-VIEW-0116: which calls give a view that may be one of any place of what they observe. The
//! type of a view tells what a verb of Actus hands out. It does not bind a C function, nor the
//! verb that hands on what one gives, in whichever unit of the program.

use crate::semantic::errors::SemanticError;

use super::program::{Entered, Frame, ProgramFacts, Seen, search};
use super::unit_facts::Call;
use crate::semantic::resolutions::Callee;

impl ProgramFacts<'_> {
    /// Rejects what a body may do with a view of a known place alone, where a call gives a
    /// foreign one.
    /// REQ-VIEW-0116
    pub(super) fn reject_foreign_views(&self) -> Result<(), SemanticError> {
        for place in self.places() {
            let frame = Frame::plain(place);
            let body = self.body(place);
            for check in &body.foreign_view_checks {
                let mut calls = body.calls.iter().filter(|call| check.calls.contains(&call.span));
                if calls.any(|call| self.gives_foreign_view(&frame, call)) {
                    return Err(check.error.clone());
                }
            }
        }
        Ok(())
    }

    /// Whether `call` of the body of `frame` takes a C function that gives a view, or a verb that
    /// gives one and calls such a function, directly or through others.
    fn gives_foreign_view(&self, frame: &Frame, call: &Call) -> bool {
        let mut entered = Entered::new();
        let mut look = |frame: &Frame| {
            let body = self.body(frame.place);
            match body.gives_view {
                true if body.calls.iter().any(|call| self.takes_c_function(call)) => {
                    Seen::Found(())
                }
                true => Seen::Next(self.calls(frame)),
                false => Seen::Next(Vec::new()),
            }
        };
        self.takes_c_function(call)
            || self
                .call_steps(frame, call)
                .into_iter()
                .any(|step| search(step, &mut entered, &mut look).is_some())
    }

    /// Whether `call` takes a C function that may give a view.
    fn takes_c_function(&self, call: &Call) -> bool {
        let Callee::Callable(id) = &call.callee else { return false };
        self.units.iter().any(|unit| unit.foreign.contains(id))
    }
}
