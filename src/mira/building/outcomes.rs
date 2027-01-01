//! What a `?` means: the `Ok` of an outcome is taken out of it, and an `Err` leaves the verb.

use crate::ast::{Expr, HeldType};
use crate::lexer::SourceSpan;
use crate::mira::action::{Operand, Origin, Rvalue, StatementKind, TagArm, TerminatorKind};
use crate::mira::place::{Part, Place};

use super::bodies::{BodyBuilder, Stop, Unbuilt};
use super::operands::Taking;

impl BodyBuilder<'_> {
    /// Takes the `Ok` out of the outcome `expression` for the `?` at `span`, and gives the place
    /// where it lies; `None` for an `Ok` that holds nothing. On the path of an `Err` the caller is
    /// given the same `Err`, and the body ends.
    /// REQ-CG-0111
    pub(super) fn tried(
        &mut self,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<Option<Place>, Stop> {
        let no_outcome = Unbuilt { form: "a `?` of no outcome", span };
        let outcome = Place::whole(self.temporary_value(expression, Taking::Whole)?);
        let held = outcome.slot(&self.body).ok_or(no_outcome)?;
        let [taken, left] = ["Ok", "Err"].map(|name| self.declarations.variant(held.ty, name));
        let (taken, left) = taken.zip(left).ok_or(no_outcome)?;
        let goes_on = self.new_block();
        let leaves = self.new_block();
        let arms = vec![
            TagArm { variant: taken, block: goes_on },
            TagArm { variant: left, block: leaves },
        ];
        let subject = outcome.clone();
        let switch = TerminatorKind::SwitchTag { subject, arms, otherwise: None };
        self.terminate(switch, span, Origin::Try(span));
        self.enter(leaves);
        let fault = self.held_payload(&outcome, left);
        self.returned_outcome("Err", fault, span)?;
        self.leave_scopes(0);
        self.terminate(TerminatorKind::Return, span, Origin::Try(span));
        self.enter(goes_on);
        Ok(self.held_payload(&outcome, taken))
    }

    /// The only slot of the variant `variant` of the outcome at `place`; `None` for one that holds
    /// nothing.
    /// REQ-CG-0057
    fn held_payload(&self, place: &Place, variant: usize) -> Option<Place> {
        let ty = place.slot(&self.body)?.ty;
        let held = self.declarations.payload(ty, variant, 0)?;
        let part = Part::Payload { variant, slot: 0 };
        (!holds_nothing(held)).then(|| place.clone().then(part, held))
    }

    /// Makes the result of the body: the variant `name` of its outcome, with what lies at
    /// `payload`.
    /// REQ-CG-0111
    pub(super) fn returned_outcome(
        &mut self,
        name: &str,
        payload: Option<Place>,
        span: SourceSpan,
    ) -> Result<(), Stop> {
        let no_outcome = Unbuilt { form: "a `?` in a verb without an outcome", span };
        let target = self.body.result().map(Place::whole).ok_or(no_outcome)?;
        let ty = target.slot(&self.body).ok_or(no_outcome)?.ty;
        let variant = self.declarations.variant(ty, name).ok_or(no_outcome)?;
        let slots: Vec<(usize, Operand)> = match payload {
            Some(payload) => {
                let slot = self.declarations.payload(ty, variant, 0).ok_or(no_outcome)?;
                vec![(0, self.taken(payload, Taking::of(slot)))]
            }
            None => Vec::new(),
        };
        let value = Rvalue::Variant { ty, variant, slots };
        self.act(StatementKind::Assign { target, value }, span, Origin::Try(span));
        Ok(())
    }
}

/// Whether a slot of this type holds nothing.
fn holds_nothing(held: HeldType) -> bool {
    held.language_name() == Some("Void")
}
